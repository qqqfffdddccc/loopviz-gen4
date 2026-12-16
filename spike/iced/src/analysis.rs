//! Порт разбора звука из `packages/engine/src/analysis.ts` и расписания волн из
//! `packages/modules-builtin/src/hero/ring-schedule.ts` + `sky/halo-pulse.ts`.
//! Константы и формулы те же, чтобы картинка совпадала с веб-версией.

use rustfft::{num_complex::Complex32, FftPlanner};

pub const ANALYSIS_FPS: f32 = 60.0;
pub const FFT_SIZE: usize = 2048;
pub const BAND_COUNT: usize = 8;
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
    /// Пары [min, max], 2 * WAVE_POINTS (волна в веб-версии рисуется по ним).
    #[allow(dead_code)]
    pub peaks: Vec<f32>,
    /// Онсеты для ударных волн (`extractOnsets` по пикам).
    pub onsets: Vec<Onset>,
    pub bpm: f32,
}

#[derive(Clone, Copy, Default)]
pub struct AudioSample {
    pub rms: f32,
    pub onset: f32,
    pub bands: [f32; BAND_COUNT],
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
        for (b, &(lo, hi)) in ranges.iter().enumerate() {
            let sum: f32 = magnitude[lo..=hi].iter().map(|m| m * m).sum();
            let amp = (sum / (hi - lo + 1) as f32).sqrt();
            bands[frame * BAND_COUNT + b] = amp_to_unit(amp, BAND_DB_FLOOR, BAND_DB_CEIL);
        }
        if frame > 0 {
            flux[frame] = (1..half).map(|k| (log_cur[k] - log_prev[k]).max(0.0)).sum();
        }
        log_prev.copy_from_slice(&log_cur);
    }

    let onset = pick_onsets(&flux);
    let peaks = compute_peaks(mono);
    let onsets = extract_onsets(&peaks, duration, SHOCKWAVE_SENSITIVITY);
    let bpm = estimate_bpm(&onset, duration);
    Analysis { duration, frame_count, rms, onset, bands, peaks, onsets, bpm }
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
        AudioSample { rms: lerp(self.rms[i0], self.rms[i1]), onset: lerp(self.onset[i0], self.onset[i1]), bands }
    }
}

/// В приложении BPM берётся из проекта или MIDI. В прототипе его нет: луп обычно занимает 1, 2, 4, 8 или 16
/// тактов 4/4, поэтому кандидаты — BPM, при которых в файл укладывается такое число тактов, в диапазоне 85..180.
/// Из них выбирается лучший по автокорреляции огибающей онсетов. Если кандидатов нет, ищем по сетке 85..180.
fn estimate_bpm(env: &[f32], duration: f32) -> f32 {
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

// ---------- ring-schedule.ts ----------

#[derive(Clone, Copy)]
pub struct Onset {
    pub time: f32,
    pub strength: f32,
}

#[derive(Clone, Copy)]
pub struct RingBirth {
    pub age: f32,
    pub strength: f32,
}

const LOOKBACK_SEC: f32 = 0.05;
const MIN_GAP_SEC: f32 = 0.12;
const ABSOLUTE_FLUX_FLOOR: f32 = 0.015;

pub fn extract_onsets(peaks: &[f32], duration: f32, sensitivity: f32) -> Vec<Onset> {
    let count = peaks.len() / 2;
    if count < 8 || !(duration > 0.0) {
        return vec![];
    }
    let env: Vec<f32> = (0..count).map(|i| peaks[2 * i].abs().max(peaks[2 * i + 1].abs())).collect();
    let per_sec = count as f32 / duration;
    let lookback = 2.max((LOOKBACK_SEC * per_sec).round() as usize);
    let gap = 2.max((MIN_GAP_SEC * per_sec).round() as usize);
    let mut prefix = vec![0.0f64; count + 1];
    for i in 0..count {
        prefix[i + 1] = prefix[i] + env[i] as f64;
    }
    let mut flux = vec![0.0f32; count];
    let mut max_flux = 0.0f32;
    for i in 0..count {
        let from = i.saturating_sub(lookback);
        let mean = if i > from { ((prefix[i] - prefix[from]) / (i - from) as f64) as f32 } else { 0.0 };
        flux[i] = (env[i] - mean).max(0.0);
        max_flux = max_flux.max(flux[i]);
    }
    if max_flux <= ABSOLUTE_FLUX_FLOOR {
        return vec![];
    }
    let k = sensitivity.clamp(0.0, 1.0);
    let threshold = ABSOLUTE_FLUX_FLOOR.max(max_flux * (0.55 - 0.45 * k));
    let mut onsets = Vec::new();
    let mut last: i64 = i64::MIN / 2;
    for i in 0..count {
        let v = flux[i];
        if v < threshold {
            continue;
        }
        let lo = i.saturating_sub(gap);
        let hi = (count - 1).min(i + gap);
        let is_peak = (lo..=hi).all(|j| !(flux[j] > v || (flux[j] == v && j < i)));
        if !is_peak || (i as i64 - last) < gap as i64 {
            continue;
        }
        last = i as i64;
        onsets.push(Onset { time: i as f32 / per_sec, strength: (v / max_flux).min(1.0) });
    }
    onsets
}

fn last_index_before(onsets: &[Onset], time: f32, inclusive: bool) -> isize {
    onsets.partition_point(|o| if inclusive { o.time <= time } else { o.time < time }) as isize - 1
}

/// Кольца, живые в момент `now`; фрагмент замкнут (`activeRings`).
pub fn active_rings(onsets: &[Onset], now: f32, life: f32, span: (f32, f32), max: usize) -> Vec<RingBirth> {
    let mut rings = Vec::new();
    let mut i = last_index_before(onsets, now, true);
    while i >= 0 && rings.len() < max {
        let o = onsets[i as usize];
        if o.time < span.0 || now - o.time > life {
            break;
        }
        rings.push(RingBirth { age: now - o.time, strength: o.strength });
        i -= 1;
    }
    let length = span.1 - span.0;
    if length > 0.0 {
        let mut i = last_index_before(onsets, span.1, false);
        while i >= 0 && rings.len() < max {
            let o = onsets[i as usize];
            if o.time < span.0 {
                break;
            }
            let age = now - o.time + length;
            if age > life {
                break;
            }
            i -= 1;
            if o.time <= now {
                continue;
            }
            rings.push(RingBirth { age, strength: o.strength });
        }
    }
    rings
}

// ---------- halo-pulse.ts ----------

const BEATS_PER_BAR: f32 = 4.0;

fn clamp01(x: f32) -> f32 {
    if x.is_finite() { x.clamp(0.0, 1.0) } else { 0.0 }
}

fn beat_pulse(beat: f32) -> f32 {
    let index = beat.floor();
    let phase = beat - index;
    let slot = index.rem_euclid(BEATS_PER_BAR);
    let gain = if slot == 0.0 { 1.0 } else { 0.6 };
    gain * (-phase * 6.0).exp()
}

pub struct HaloDrive {
    pub level: f32,
    pub kick: f32,
    pub sparkle: f32,
    pub ring_scale: f32,
    pub bloom: f32,
    pub core_scale: f32,
}

pub fn halo_drive(audio: &AudioSample, beat: f32, react: f32) -> HaloDrive {
    let k = clamp01(react);
    let level = clamp01(audio.rms * 1.4);
    let pulse = clamp01(audio.onset).max(beat_pulse(beat) * 0.5).min(1.0);
    let low = clamp01((audio.bands[0] + audio.bands[1]) / 2.0);
    let high = clamp01((audio.bands[5] + audio.bands[6] + audio.bands[7]) / 3.0);
    let kick = clamp01((low * 1.15).max(pulse));
    let sparkle = clamp01(high * 1.8);
    HaloDrive {
        level,
        kick,
        sparkle: sparkle * k,
        ring_scale: 1.0 + 0.06 * k * kick,
        bloom: 1.0 + k * (0.5 * level + 0.9 * kick),
        core_scale: 1.0 + k * (0.6 * level + 0.45 * kick),
    }
}

pub const SHOCKWAVE_LIFE_SEC: f32 = 0.6;
pub const SHOCKWAVE_MAX: usize = 4;
const SHOCKWAVE_SENSITIVITY: f32 = 0.6;

/// Радиус, ширина и яркость волны в долях радиуса гало (`shockwaveState`).
pub fn shockwave_state(age: f32, strength: f32) -> (f32, f32, f32) {
    let t = age / SHOCKWAVE_LIFE_SEC;
    if !(0.0..1.0).contains(&t) || !(strength > 0.0) {
        return (0.0, 0.0, 0.0);
    }
    let ease = 1.0 - (1.0 - t).powi(3);
    let fade = (t / 0.08).min(1.0);
    (
        0.3 + (2.4 - 0.3) * ease,
        0.035 + 0.07 * t,
        strength.min(1.0) * (1.0 - t).powf(1.6) * fade * fade * (3.0 - 2.0 * fade),
    )
}

/// Волны на каждую долю, если онсетов нет (`beatRings`).
pub fn beat_rings(beat: f32, bpm: f32, max: usize) -> Vec<RingBirth> {
    let spb = 60.0 / bpm.max(1.0);
    let mut rings = Vec::new();
    let mut k = beat.floor();
    while rings.len() < max {
        let age = (beat - k) * spb;
        if age > SHOCKWAVE_LIFE_SEC {
            break;
        }
        let strong = k.rem_euclid(BEATS_PER_BAR) == 0.0;
        rings.push(RingBirth { age, strength: if strong { 1.0 } else { 0.6 } });
        k -= 1.0;
    }
    rings
}
