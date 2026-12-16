//! Декодирование (symphonia) и воспроизведение по кругу (cpal).
//! Позиция воспроизведения хранится в атомике и служит часами для превью, как AudioContext.currentTime в веб-версии.

use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

pub struct Clip {
    pub sample_rate: u32,
    /// По каналам.
    pub channels: Vec<Vec<f32>>,
}

impl Clip {
    pub fn mono(&self) -> Vec<f32> {
        let n = self.channels[0].len();
        let g = 1.0 / self.channels.len() as f32;
        (0..n).map(|i| self.channels.iter().map(|c| c[i]).sum::<f32>() * g).collect()
    }
}

pub fn decode(path: &Path) -> Result<Clip, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| e.to_string())?;
    let track = format.default_track(TrackType::Audio).ok_or("нет аудиодорожки")?;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or("нет параметров кодека")?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|e| e.to_string())?;
    let track_id = track.id;

    let mut rate = 0u32;
    let mut chans: Vec<Vec<f32>> = Vec::new();
    let mut planar: Vec<Vec<f32>> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SymError::IoError(_)) => break,
            Err(e) => return Err(e.to_string()),
        };
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(buf) => {
                rate = buf.spec().rate();
                buf.copy_to_vecs_planar::<f32>(&mut planar);
                if chans.is_empty() {
                    chans = vec![Vec::new(); planar.len()];
                }
                for (dst, src) in chans.iter_mut().zip(&planar) {
                    dst.extend_from_slice(src);
                }
            }
            Err(SymError::DecodeError(_)) => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    if chans.is_empty() || chans[0].is_empty() || rate == 0 {
        return Err("пустой файл".into());
    }
    Ok(Clip { sample_rate: rate, channels: chans })
}

struct Shared {
    /// Стерео, чередование L R, уже в частоте устройства.
    samples: Vec<f32>,
    frames: u64,
    pos: AtomicU64,
    playing: AtomicBool,
}

pub struct Player {
    shared: Arc<Shared>,
    device_rate: u32,
    _stream: cpal::Stream,
}

impl Player {
    pub fn new(clip: &Clip) -> Result<Player, String> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or("нет устройства вывода")?;
        let supported = device.default_output_config().map_err(|e| e.to_string())?;
        let config = supported.config();
        let device_rate = config.sample_rate;
        let out_ch = config.channels as usize;

        let samples = resample_stereo(clip, device_rate);
        let frames = (samples.len() / 2) as u64;
        let shared = Arc::new(Shared { samples, frames, pos: AtomicU64::new(0), playing: AtomicBool::new(false) });

        let s = shared.clone();
        let fill = move |out: &mut dyn FnMut(usize, f32), len: usize| {
            let playing = s.playing.load(Ordering::Relaxed);
            let mut pos = s.pos.load(Ordering::Relaxed);
            for f in 0..len / out_ch {
                let (l, r) = if playing {
                    let i = (pos % s.frames) as usize * 2;
                    pos += 1;
                    (s.samples[i], s.samples[i + 1])
                } else {
                    (0.0, 0.0)
                };
                for c in 0..out_ch {
                    out(f * out_ch + c, if c % 2 == 0 { l } else { r });
                }
            }
            if playing {
                s.pos.store(pos % s.frames, Ordering::Relaxed);
            }
        };
        let err = |e| eprintln!("audio stream error: {e}");
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => {
                device.build_output_stream::<f32, _, _>(
                    config,
                    move |data, _| {
                        let len = data.len();
                        fill(&mut |i, v| data[i] = v, len)
                    },
                    err,
                    None,
                )
            }
            cpal::SampleFormat::I16 => {
                device.build_output_stream::<i16, _, _>(
                    config,
                    move |data, _| {
                        let len = data.len();
                        fill(&mut |i, v| data[i] = (v.clamp(-1.0, 1.0) * 32767.0) as i16, len)
                    },
                    err,
                    None,
                )
            }
            other => return Err(format!("формат вывода {other:?} не поддержан в прототипе")),
        }
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Player { shared, device_rate, _stream: stream })
    }

    pub fn play(&self) {
        self.shared.playing.store(true, Ordering::Relaxed);
    }

    pub fn stop(&self) {
        self.shared.playing.store(false, Ordering::Relaxed);
        self.shared.pos.store(0, Ordering::Relaxed);
    }

    pub fn is_playing(&self) -> bool {
        self.shared.playing.load(Ordering::Relaxed)
    }

    /// Секунды от начала лупа. Точность ограничена размером буфера устройства.
    pub fn position(&self) -> f32 {
        self.shared.pos.load(Ordering::Relaxed) as f32 / self.device_rate as f32
    }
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
