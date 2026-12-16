//! Воспроизведение (cpal): фрагмент исходника по кругу. Позиция в атомике — часы превью.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use loopviz_core::audio::Clip;

struct Shared {
    /// Стерео, чередование L R, в частоте устройства.
    samples: Vec<f32>,
    /// Фрагмент в кадрах устройства.
    start: AtomicU64,
    end: AtomicU64,
    /// Позиция от начала фрагмента.
    pos: AtomicU64,
    playing: AtomicBool,
}

pub struct Player {
    shared: Arc<Shared>,
    rate: u32,
    _stream: cpal::Stream,
}

/// Линейная передискретизация в частоту устройства, моно дублируется в оба канала.
fn resample_stereo(clip: &Clip, rate: u32) -> Vec<f32> {
    let l = &clip.channels[0];
    let r = clip.channels.get(1).unwrap_or(l);
    let n = l.len();
    let ratio = clip.sample_rate as f64 / rate as f64;
    let out_n = ((n as f64) / ratio).floor() as usize;
    let mut out = Vec::with_capacity(out_n * 2);
    for i in 0..out_n {
        let x = i as f64 * ratio;
        let i0 = x.floor() as usize;
        let i1 = (i0 + 1).min(n - 1);
        let k = (x - i0 as f64) as f32;
        out.push(l[i0] + (l[i1] - l[i0]) * k);
        out.push(r[i0] + (r[i1] - r[i0]) * k);
    }
    out
}

impl Player {
    pub fn new(clip: &Clip) -> Result<Player, String> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or("нет устройства вывода звука")?;
        let supported = device.default_output_config().map_err(|e| e.to_string())?;
        let config = supported.config();
        let rate = config.sample_rate;
        let ch = config.channels as usize;
        let samples = resample_stereo(clip, rate);
        let frames = (samples.len() / 2) as u64;
        let shared = Arc::new(Shared {
            samples,
            start: AtomicU64::new(0),
            end: AtomicU64::new(frames),
            pos: AtomicU64::new(0),
            playing: AtomicBool::new(false),
        });
        let s = shared.clone();
        let fill = move |out: &mut dyn FnMut(usize, f32), len: usize| {
            let playing = s.playing.load(Ordering::Relaxed);
            let start = s.start.load(Ordering::Relaxed);
            let len_frames = s.end.load(Ordering::Relaxed).saturating_sub(start).max(1);
            let total = (s.samples.len() / 2) as u64;
            let mut pos = s.pos.load(Ordering::Relaxed);
            for f in 0..len / ch {
                let (l, r) = if playing {
                    let i = ((start + pos % len_frames).min(total.saturating_sub(1))) as usize * 2;
                    pos += 1;
                    (s.samples[i], s.samples[i + 1])
                } else {
                    (0.0, 0.0)
                };
                for c in 0..ch {
                    out(f * ch + c, if c % 2 == 0 { l } else { r });
                }
            }
            if playing {
                s.pos.store(pos % len_frames, Ordering::Relaxed);
            }
        };
        let err = |e| eprintln!("[audio] {e}");
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => {
                device.build_output_stream::<f32, _, _>(config, move |d, _| {
                    let n = d.len();
                    fill(&mut |i, v| d[i] = v, n)
                }, err, None)
            }
            cpal::SampleFormat::I16 => {
                device.build_output_stream::<i16, _, _>(config, move |d, _| {
                    let n = d.len();
                    fill(&mut |i, v| d[i] = (v.clamp(-1.0, 1.0) * 32767.0) as i16, n)
                }, err, None)
            }
            other => return Err(format!("формат вывода {other:?} не поддержан")),
        }
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Player { shared, rate, _stream: stream })
    }

    /// Фрагмент исходника в секундах; позиция остаётся внутри него.
    pub fn set_fragment(&self, start_sec: f32, end_sec: f32) {
        let s = (start_sec.max(0.0) as f64 * self.rate as f64) as u64;
        let e = ((end_sec.max(start_sec) as f64) * self.rate as f64) as u64;
        self.shared.start.store(s, Ordering::Relaxed);
        self.shared.end.store(e.max(s + 1), Ordering::Relaxed);
    }

    pub fn play(&self) {
        self.shared.playing.store(true, Ordering::Relaxed);
    }

    pub fn pause(&self) {
        self.shared.playing.store(false, Ordering::Relaxed);
    }

    pub fn stop(&self) {
        self.pause();
        self.shared.pos.store(0, Ordering::Relaxed);
    }

    #[allow(dead_code)]
    pub fn seek(&self, sec_in_fragment: f32) {
        self.shared.pos.store((sec_in_fragment.max(0.0) as f64 * self.rate as f64) as u64, Ordering::Relaxed);
    }

    pub fn is_playing(&self) -> bool {
        self.shared.playing.load(Ordering::Relaxed)
    }

    /// Секунды от начала фрагмента.
    pub fn position(&self) -> f32 {
        self.shared.pos.load(Ordering::Relaxed) as f32 / self.rate as f32
    }
}
