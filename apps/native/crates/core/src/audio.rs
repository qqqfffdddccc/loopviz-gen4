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

