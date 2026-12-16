//! MIDI: разбор файла (midly), модель дорожек и запросы окна нот (порт midi-parse.ts и midi-model.ts).

use std::collections::HashMap;
use std::path::Path;

use midly::{MetaMessage, MidiMessage, Smf, Timing, TrackEventKind};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct NoteEvent {
    pub pitch: u8,
    /// 0..1
    pub velocity: f32,
    /// Секунды.
    pub start: f32,
    pub end: f32,
    pub track: u16,
}

#[derive(Clone, Debug)]
pub struct TrackInfo {
    /// Индекс трека в исходном файле, совпадает с `NoteEvent::track`.
    pub index: u16,
    pub name: String,
    pub note_count: usize,
    pub selected: bool,
}

#[derive(Clone, Debug, Default)]
pub struct MidiModel {
    pub tracks: Vec<TrackInfo>,
    /// Ноты всех треков по возрастанию start.
    pub notes: Vec<NoteEvent>,
    /// Первый темп файла.
    pub tempo: Option<f32>,
    pub time_signature: Option<(u8, u8)>,
}

pub const DEFAULT_RANGE: [u8; 2] = [36, 84];

pub fn load(path: &Path) -> Result<MidiModel, String> {
    parse(&std::fs::read(path).map_err(|e| e.to_string())?)
}

pub fn parse(data: &[u8]) -> Result<MidiModel, String> {
    let smf = Smf::parse(data).map_err(|e| format!("MIDI: {e}"))?;
    let tpq = match smf.header.timing {
        Timing::Metrical(t) => t.as_int() as f64,
        Timing::Timecode(..) => return Err("MIDI с SMPTE-таймингом не поддержан".into()),
    };
    let mut tempo_map: Vec<(u64, f64)> = vec![(0, 500_000.0)];
    let mut first_tempo = None;
    let mut signature = None;
    for track in &smf.tracks {
        let mut tick = 0u64;
        for ev in track {
            tick += ev.delta.as_int() as u64;
            match ev.kind {
                TrackEventKind::Meta(MetaMessage::Tempo(us)) => {
                    tempo_map.push((tick, us.as_int() as f64));
                    if first_tempo.is_none() {
                        first_tempo = Some(60_000_000.0 / us.as_int() as f64);
                    }
                }
                TrackEventKind::Meta(MetaMessage::TimeSignature(n, d, ..)) if signature.is_none() => {
                    signature = Some((n, 1u8 << d));
                }
                _ => {}
            }
        }
    }
    tempo_map.sort_by_key(|(t, _)| *t);
    let seconds = |tick: u64| -> f32 {
        let (mut sec, mut last, mut us) = (0.0f64, 0u64, 500_000.0);
        for &(t, u) in &tempo_map {
            if t >= tick {
                break;
            }
            sec += (t - last) as f64 * us / tpq / 1e6;
            last = t;
            us = u;
        }
        (sec + (tick - last) as f64 * us / tpq / 1e6) as f32
    };
    let mut tracks = Vec::new();
    let mut notes = Vec::new();
    for (ti, track) in smf.tracks.iter().enumerate() {
        let mut tick = 0u64;
        let mut name = None;
        let mut open: HashMap<(u8, u8), (u64, u8)> = HashMap::new();
        let mut count = 0;
        for ev in track {
            tick += ev.delta.as_int() as u64;
            match ev.kind {
                TrackEventKind::Meta(MetaMessage::TrackName(bytes)) if name.is_none() => {
                    name = Some(String::from_utf8_lossy(bytes).trim().to_string());
                }
                TrackEventKind::Midi { channel, message } => {
                    let (on, key, vel) = match message {
                        MidiMessage::NoteOn { key, vel } => (vel.as_int() > 0, key.as_int(), vel.as_int()),
                        MidiMessage::NoteOff { key, vel } => (false, key.as_int(), vel.as_int()),
                        _ => continue,
                    };
                    let id = (channel.as_int(), key);
                    if on {
                        open.insert(id, (tick, vel));
                    } else if let Some((start, v)) = open.remove(&id) {
                        notes.push(NoteEvent {
                            pitch: key,
                            velocity: v as f32 / 127.0,
                            start: seconds(start),
                            end: seconds(tick),
                            track: ti as u16,
                        });
                        count += 1;
                    }
                }
                _ => {}
            }
        }
        if count > 0 {
            let name = name.filter(|n| !n.is_empty()).unwrap_or_else(|| format!("TRACK {}", ti + 1));
            tracks.push(TrackInfo { index: ti as u16, name, note_count: count, selected: true });
        }
    }
    notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.pitch.cmp(&b.pitch)));
    Ok(MidiModel { tracks, notes, tempo: first_tempo.map(|t| (t * 100.0).round() as f32 / 100.0), time_signature: signature })
}

/// Индекс для выбранных треков со смещением (createMidiQuery).
#[derive(Clone, Debug, Default)]
pub struct MidiQuery {
    notes: Vec<NoteEvent>,
    max_duration: f32,
    pub range: [u8; 2],
}

impl MidiQuery {
    pub fn new(model: &MidiModel, offset_sec: f32) -> MidiQuery {
        let selected: Vec<u16> = model.tracks.iter().filter(|t| t.selected).map(|t| t.index).collect();
        let notes: Vec<NoteEvent> = model
            .notes
            .iter()
            .filter(|n| selected.contains(&n.track))
            .map(|n| NoteEvent { start: n.start + offset_sec, end: n.end + offset_sec, ..*n })
            .collect();
        let max_duration = notes.iter().map(|n| n.end - n.start).fold(0.0, f32::max);
        let range = match (notes.iter().map(|n| n.pitch).min(), notes.iter().map(|n| n.pitch).max()) {
            (Some(lo), Some(hi)) => [lo, hi],
            _ => DEFAULT_RANGE,
        };
        MidiQuery { notes, max_duration, range }
    }

    pub fn note_count(&self) -> usize {
        self.notes.len()
    }

    fn lower_bound(&self, value: f32) -> usize {
        self.notes.partition_point(|n| n.start < value)
    }

    /// Ноты, пересекающие [t0, t1).
    pub fn notes_in_window(&self, t0: f32, t1: f32) -> Vec<NoteEvent> {
        let mut out = Vec::new();
        for n in &self.notes[self.lower_bound(t0 - self.max_duration)..] {
            if n.start >= t1 {
                break;
            }
            if n.end > t0 {
                out.push(*n);
            }
        }
        out
    }

    /// Ноты, звучащие в момент t.
    pub fn active_at(&self, t: f32) -> Vec<NoteEvent> {
        let mut out = Vec::new();
        for n in &self.notes[self.lower_bound(t - self.max_duration)..] {
            if n.start > t {
                break;
            }
            if n.end > t {
                out.push(*n);
            }
        }
        out
    }
}
