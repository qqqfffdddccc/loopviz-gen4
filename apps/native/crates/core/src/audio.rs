//! Декодирование аудиофайлов (symphonia): WAV, MP3, FLAC, OGG.

use std::fs::File;
use std::path::Path;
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


/// Полуокно кроссфейда на стыке копий фрагмента (export/audio.ts).
pub const SEAM_CROSSFADE_SEC: f32 = 0.005;

/// Дорожка ролика: фрагмент [start, end) исходника, повторённый до длины `total_sec`.
/// На стыках окно равной мощности переводит продолжение конца фрагмента в материал перед его началом,
/// если в исходнике хватает материала по обе стороны; иначе звук повторяется как есть.
pub fn loop_track(clip: &Clip, start_sec: f32, end_sec: f32, total_sec: f32) -> Vec<Vec<f32>> {
    let sr = clip.sample_rate as f32;
    let total = (total_sec * sr).round().max(0.0) as usize;
    let available = clip.channels.first().map_or(0, |c| c.len());
    let start = ((start_sec * sr).round().max(0.0) as usize).min(available);
    let end = ((end_sec * sr).round().max(0.0) as usize).clamp(start, available);
    let length = end - start;
    if length == 0 {
        return clip.channels.iter().map(|_| vec![0.0; total]).collect();
    }
    let half = (((SEAM_CROSSFADE_SEC * sr).round() as usize).min(length)) / 2;
    let half = if half > 0 && start >= half && end + half <= available { half } else { 0 };
    clip.channels
        .iter()
        .map(|ch| {
            let mut out: Vec<f32> = (0..total).map(|n| ch[start + n % length]).collect();
            if half > 0 {
                let width = (half * 2) as f32;
                let mut seam = length;
                while seam - half < total {
                    let from = seam - half;
                    for n in from..(seam + half).min(total) {
                        let offset = n as isize - seam as isize;
                        let tail = ch[(start as isize + length as isize + offset) as usize];
                        let head = ch[(start as isize + offset) as usize];
                        let angle = ((n - from) as f32 + 0.5) / width * std::f32::consts::FRAC_PI_2;
                        out[n] = tail * angle.cos() + head * angle.sin();
                    }
                    seam += length;
                }
            }
            out
        })
        .collect()
}

/// WAV с float32 PCM (формат 3), каналы чередуются.
pub fn write_wav(path: &Path, channels: &[Vec<f32>], sample_rate: u32) -> Result<(), String> {
    use std::io::Write;
    let ch = channels.len().max(1) as u16;
    let frames = channels.first().map_or(0, |c| c.len());
    let data_len = frames as u32 * ch as u32 * 4;
    let mut buf = Vec::with_capacity(44 + data_len as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_len).to_le_bytes());
    buf.extend_from_slice(b"WAVEfmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&3u16.to_le_bytes());
    buf.extend_from_slice(&ch.to_le_bytes());
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&(sample_rate * ch as u32 * 4).to_le_bytes());
    buf.extend_from_slice(&(ch * 4).to_le_bytes());
    buf.extend_from_slice(&32u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..frames {
        for c in channels {
            buf.extend_from_slice(&c[i].to_le_bytes());
        }
    }
    let mut f = File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    f.write_all(&buf).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loop_track_has_exact_length_and_repeats_fragment() {
        let clip = Clip { sample_rate: 100, channels: vec![(0..1000).map(|i| i as f32).collect()] };
        let out = loop_track(&clip, 1.0, 2.0, 3.5);
        assert_eq!(out[0].len(), 350);
        assert_eq!(out[0][0], 100.0);
        assert_eq!(out[0][150], 150.0);
    }
}
