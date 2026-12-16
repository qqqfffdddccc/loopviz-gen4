//! Разбор звука (порт `packages/engine/src/analysis.ts`): RMS, 8 полос, 64 лог-полосы спектра, онсеты, пики.
//! Константы и формулы те же, что в движке, поэтому модули получают те же значения.

use rustfft::{num_complex::Complex32, FftPlanner};

pub const ANALYSIS_FPS: f32 = 60.0;
pub const FFT_SIZE: usize = 2048;
pub const BAND_COUNT: usize = 8;
pub const SPECTRUM_BINS: usize = 64;
pub const WAVE_POINTS: usize = 4096;
const BAND_MIN_HZ: f32 = 30.0;
const BAND_MAX_HZ: f32 = 16000.0;

const BAND_DB_FLOOR: f32 = -72.0;
const BAND_DB_CEIL: f32 = -6.0;
const RMS_DB_FLOOR: f32 = -48.0;
const ONSET_DECAY: f32 = 0.85;
const PEAK_RADIUS: usize = 3;
const MEAN_RADIUS: usize = 8;

/// Плоские массивы по кадрам анализа (60 в секунду), как `AudioAnalysis` в движке.
pub struct Analysis {
    pub duration: f32,
    pub frame_count: usize,
    pub rms: Vec<f32>,
    pub onset: Vec<f32>,
    /// frame_count * BAND_COUNT
    pub bands: Vec<f32>,
    /// frame_count * SPECTRUM_BINS
    pub spectrum: Vec<f32>,
    /// Пары [min, max], 2 * WAVE_POINTS.
    pub peaks: Vec<f32>,
    /// Оценка темпа по огибающей онсетов (если темп не задан проектом или MIDI).
    pub bpm: f32,
}

#[derive(Clone, Copy)]
pub struct AudioSample {
    pub rms: f32,
    pub onset: f32,
    pub bands: [f32; BAND_COUNT],
    pub spectrum: [f32; SPECTRUM_BINS],
}

impl Default for AudioSample {
    fn default() -> Self {
        AudioSample { rms: 0.0, onset: 0.0, bands: [0.0; BAND_COUNT], spectrum: [0.0; SPECTRUM_BINS] }
    }
}

fn band_edges(count: usize) -> Vec<f32> {
    let ratio = BAND_MAX_HZ / BAND_MIN_HZ;
    (0..=count).map(|i| BAND_MIN_HZ * ratio.powf(i as f32 / count as f32)).collect()
}

/// Диапазон бинов (включительно) для каждой лог-полосы.
fn band_bin_ranges(count: usize, sample_rate: f32) -> Vec<(usize, usize)> {
    let bin_hz = sample_rate / FFT_SIZE as f32;
    let max_bin = (FFT_SIZE / 2) as i64;
    let edges = band_edges(count);
    (0..count)
        .map(|i| {
            let from = edges[i];
            let to = edges[i + 1];
            let mut lo = (from / bin_hz).ceil() as i64;
            let mut hi = (to / bin_hz).ceil() as i64 - 1;
            if hi < lo {
                lo = ((from * to).sqrt() / bin_hz).round() as i64;
                hi = lo;
            }
            (lo.clamp(1, max_bin) as usize, hi.clamp(1, max_bin) as usize)
        })
        .collect()
}

fn soft_compress(x: f32) -> f32 {
    let c = x.clamp(0.0, 1.0);
    c * (2.0 - c)
}

fn amp_to_unit(amplitude: f32, floor_db: f32, ceil_db: f32) -> f32 {
    let db = 20.0 * (amplitude + 1e-9).log10();
    soft_compress((db - floor_db) / (ceil_db - floor_db))
}

fn compute_peaks(mono: &[f32]) -> Vec<f32> {
    let n = mono.len();
    let mut peaks = vec![0.0; WAVE_POINTS * 2];
    if n == 0 {
        return peaks;
    }
    for p in 0..WAVE_POINTS {
        let from = (n - 1).min(p * n / WAVE_POINTS);
        let to = (from + 1).max(n.min((p + 1) * n / WAVE_POINTS));
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for &v in &mono[from..to] {
            lo = lo.min(v);
            hi = hi.max(v);
        }
        peaks[p * 2] = lo;
        peaks[p * 2 + 1] = hi;
    }
    peaks
}

/// Локальные максимумы потока выше скользящего среднего с затухающим хвостом (`pickOnsets`).
fn pick_onsets(flux: &[f32]) -> Vec<f32> {
    let n = flux.len();
    let mut peaks = vec![0.0f32; n];
    let max = flux.iter().copied().fold(0.0f32, f32::max);
    if max <= 0.0 {
        return peaks;
    }
    let mut idx = Vec::new();
    for i in 0..n {
        let value = flux[i];
        let lo = i.saturating_sub(PEAK_RADIUS);
        let hi = (n - 1).min(i + PEAK_RADIUS);
        let is_max = (lo..=hi).all(|j| !(flux[j] > value || (flux[j] == value && j < i)));
        if !is_max {
            continue;
        }
        let lo = i.saturating_sub(MEAN_RADIUS);
        let hi = (n - 1).min(i + MEAN_RADIUS);
        let mean = flux[lo..=hi].iter().sum::<f32>() / (hi - lo + 1) as f32;
        if value > mean * 1.5 + max * 0.05 {
            idx.push(i);
        }
    }
    if idx.is_empty() {
        return peaks;
    }
    let mut strengths: Vec<f32> = idx.iter().map(|&i| flux[i]).collect();
    strengths.sort_by(|a, b| a.total_cmp(b));
    let scale = strengths[((strengths.len() - 1) as f32 * 0.9) as usize];
    for &i in &idx {
        peaks[i] = (flux[i] / scale).min(1.0);
    }
    let mut held = 0.0f32;
    peaks
        .iter()
        .map(|&p| {
            held = p.max(held * ONSET_DECAY);
            held
        })
        .collect()
}

pub fn analyze(mono: &[f32], sample_rate: u32) -> Analysis {
    let sr = sample_rate as f32;
    let duration = mono.len() as f32 / sr;
    let frame_count = (duration * ANALYSIS_FPS).floor() as usize + 1;
    let ranges = band_bin_ranges(BAND_COUNT, sr);
    let spectrum_ranges = band_bin_ranges(SPECTRUM_BINS, sr);
    let fft = FftPlanner::<f32>::new().plan_fft_forward(FFT_SIZE);
    let window: Vec<f32> = (0..FFT_SIZE)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT_SIZE as f32).cos())
        .collect();
    let scale = 4.0 / FFT_SIZE as f32;
    let half = FFT_SIZE / 2 + 1;
    let mut buf = vec![Complex32::default(); FFT_SIZE];
    let mut scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
    let mut magnitude = vec![0.0f32; half];
    let mut log_cur = vec![0.0f32; half];
    let mut log_prev = vec![0.0f32; half];

    let mut rms = vec![0.0; frame_count];
    let mut bands = vec![0.0; frame_count * BAND_COUNT];
    let mut spectrum = vec![0.0; frame_count * SPECTRUM_BINS];
    let mut flux = vec![0.0; frame_count];

    for frame in 0..frame_count {
        let center = ((frame as f32 / ANALYSIS_FPS) * sr).round() as i64;
        let origin = center - (FFT_SIZE / 2) as i64;
        let mut energy = 0.0f32;
        for i in 0..FFT_SIZE {
            let at = origin + i as i64;
            let s = if at >= 0 && (at as usize) < mono.len() { mono[at as usize] } else { 0.0 };
            energy += s * s;
            buf[i] = Complex32::new(s * window[i], 0.0);
        }
        fft.process_with_scratch(&mut buf, &mut scratch);
        for k in 0..half {
            magnitude[k] = buf[k].norm() * scale;
            log_cur[k] = (100.0 * magnitude[k]).ln_1p();
        }
        rms[frame] = amp_to_unit((energy / FFT_SIZE as f32).sqrt(), RMS_DB_FLOOR, 0.0);
        let level = |&(lo, hi): &(usize, usize)| {
            let sum: f32 = magnitude[lo..=hi].iter().map(|m| m * m).sum();
            amp_to_unit((sum / (hi - lo + 1) as f32).sqrt(), BAND_DB_FLOOR, BAND_DB_CEIL)
        };
        for (b, r) in ranges.iter().enumerate() {
            bands[frame * BAND_COUNT + b] = level(r);
        }
        for (b, r) in spectrum_ranges.iter().enumerate() {
            spectrum[frame * SPECTRUM_BINS + b] = level(r);
        }
        if frame > 0 {
            flux[frame] = (1..half).map(|k| (log_cur[k] - log_prev[k]).max(0.0)).sum();
        }
        log_prev.copy_from_slice(&log_cur);
    }

    let onset = pick_onsets(&flux);
    let peaks = compute_peaks(mono);
    let bpm = estimate_bpm(&onset, duration);
    Analysis { duration, frame_count, rms, onset, bands, spectrum, peaks, bpm }
}

impl Analysis {
    /// Линейная интерполяция между кадрами (`sampleAnalysis`).
    pub fn sample(&self, t: f32) -> AudioSample {
        let pos = (t * ANALYSIS_FPS).clamp(0.0, (self.frame_count - 1) as f32);
        let i0 = pos.floor() as usize;
        let i1 = (i0 + 1).min(self.frame_count - 1);
        let k = pos - i0 as f32;
        let lerp = |a: f32, b: f32| a + (b - a) * k;
        let mut bands = [0.0; BAND_COUNT];
        for (j, b) in bands.iter_mut().enumerate() {
            *b = lerp(self.bands[i0 * BAND_COUNT + j], self.bands[i1 * BAND_COUNT + j]);
        }
        let mut spectrum = [0.0; SPECTRUM_BINS];
        for (j, b) in spectrum.iter_mut().enumerate() {
            *b = lerp(self.spectrum[i0 * SPECTRUM_BINS + j], self.spectrum[i1 * SPECTRUM_BINS + j]);
        }
        AudioSample { rms: lerp(self.rms[i0], self.rms[i1]), onset: lerp(self.onset[i0], self.onset[i1]), bands, spectrum }
    }
}

/// В приложении BPM берётся из проекта или MIDI. В прототипе его нет: луп обычно занимает 1, 2, 4, 8 или 16
/// тактов 4/4, поэтому кандидаты — BPM, при которых в файл укладывается такое число тактов, в диапазоне 85..180.
/// Из них выбирается лучший по автокорреляции огибающей онсетов. Если кандидатов нет, ищем по сетке 85..180.
pub fn estimate_bpm(env: &[f32], duration: f32) -> f32 {
    let score = |bpm: f32| {
        let lag = 60.0 / bpm * ANALYSIS_FPS;
        let l0 = lag.floor() as usize;
        let k = lag - l0 as f32;
        (0..env.len().saturating_sub(l0 + 1)).map(|i| env[i] * (env[i + l0] * (1.0 - k) + env[i + l0 + 1] * k)).sum::<f32>()
    };
    let in_range = |bpm: &f32| (85.0..180.0).contains(bpm);
    let mut candidates: Vec<f32> = [1.0, 2.0, 4.0, 8.0, 16.0].iter().map(|bars| bars * 240.0 / duration).filter(in_range).collect();
    if candidates.is_empty() {
        candidates = (0..380).map(|i| 85.0 + i as f32 * 0.25).collect();
    }
    candidates.into_iter().map(|b| (b, score(b))).max_by(|a, b| a.1.total_cmp(&b.1)).map_or(120.0, |(b, _)| b)
}

