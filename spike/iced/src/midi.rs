//! MIDI-файл -> ноты в секундах (midly). Темп берётся из событий Tempo всех дорожек.

use std::path::Path;

use midly::{MetaMessage, MidiMessage, Smf, Timing, TrackEventKind};

#[derive(Clone, Copy, Debug)]
pub struct Note {
    pub pitch: u8,
    pub velocity: f32,
    pub start: f32,
    pub end: f32,
    pub track: u16,
}

pub fn load(path: &Path) -> Result<Vec<Note>, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let smf = Smf::parse(&data).map_err(|e| e.to_string())?;
    let tpq = match smf.header.timing {
        Timing::Metrical(t) => t.as_int() as f64,
        Timing::Timecode(..) => return Err("SMPTE-тайминг не поддержан".into()),
    };
    // Карта темпа: (тик, микросекунд на четверть).
    let mut tempo: Vec<(u64, f64)> = vec![(0, 500_000.0)];
    for track in &smf.tracks {
        let mut tick = 0u64;
        for ev in track {
            tick += ev.delta.as_int() as u64;
            if let TrackEventKind::Meta(MetaMessage::Tempo(us)) = ev.kind {
                tempo.push((tick, us.as_int() as f64));
            }
        }
    }
    tempo.sort_by_key(|(t, _)| *t);
    let seconds = |tick: u64| -> f32 {
        let mut sec = 0.0f64;
        let mut last = 0u64;
        let mut us = 500_000.0;
        for &(t, u) in &tempo {
            if t >= tick {
                break;
            }
            sec += (t - last) as f64 * us / tpq / 1e6;
            last = t;
            us = u;
        }
        (sec + (tick - last) as f64 * us / tpq / 1e6) as f32
    };
    let mut notes = Vec::new();
    for (ti, track) in smf.tracks.iter().enumerate() {
        let mut tick = 0u64;
        let mut open: std::collections::HashMap<(u8, u8), (u64, u8)> = Default::default();
        for ev in track {
            tick += ev.delta.as_int() as u64;
            if let TrackEventKind::Midi { channel, message } = ev.kind {
                let (on, key, vel) = match message {
                    MidiMessage::NoteOn { key, vel } => (vel.as_int() > 0, key.as_int(), vel.as_int()),
                    MidiMessage::NoteOff { key, vel } => (false, key.as_int(), vel.as_int()),
                    _ => continue,
                };
                let id = (channel.as_int(), key);
                if on {
                    open.insert(id, (tick, vel));
                } else if let Some((start, v)) = open.remove(&id) {
                    notes.push(Note { pitch: key, velocity: v as f32 / 127.0, start: seconds(start), end: seconds(tick), track: ti as u16 });
                }
            }
        }
    }
    notes.sort_by(|a, b| a.start.total_cmp(&b.start));
    Ok(notes)
}
