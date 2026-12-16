//! Кадр для модулей (FrameInput из mod-api) и его сборка по времени ролика (порт frame-builder.ts).
//! Чистая функция от t и контекста: превью и экспорт получают одинаковые кадры.

use serde::Serialize;

use crate::analysis::{Analysis, AudioSample};
use crate::midi::{MidiQuery, NoteEvent, DEFAULT_RANGE};
use crate::theme::Theme;
use crate::timeline::Timeline;

pub const DEFAULT_LOOKAHEAD: f32 = 2.0;
pub const DEFAULT_LOOKBEHIND: f32 = 0.5;

#[derive(Serialize)]
pub struct AudioFrame<'a> {
    pub rms: f32,
    pub onset: f32,
    pub bands: &'a [f32],
    pub spectrum: &'a [f32],
}

#[derive(Serialize)]
pub struct MidiFrame {
    pub active: Vec<NoteEvent>,
    pub window: Vec<NoteEvent>,
    pub range: [u8; 2],
    pub lookbehind: f32,
    pub lookahead: f32,
}

#[derive(Serialize)]
pub struct Span {
    pub start: f32,
    pub end: f32,
}

/// Пики волны в кадр не входят: они неизменны и передаются модам один раз.
#[derive(Serialize)]
pub struct WaveFrame {
    pub progress: f32,
    pub fragment: Span,
}

#[derive(Serialize, Clone, Copy)]
pub struct Size {
    pub w: u32,
    pub h: u32,
    pub dpr: f32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameInput<'a> {
    pub t: f32,
    pub loop_t: f32,
    pub beat: f32,
    pub bar: f32,
    pub bpm: f32,
    pub audio: AudioFrame<'a>,
    pub midi: MidiFrame,
    pub wave: WaveFrame,
    pub theme: &'a Theme,
    pub size: Size,
}

pub struct FrameContext<'a> {
    pub analysis: Option<&'a Analysis>,
    pub midi: Option<&'a MidiQuery>,
    pub timeline: &'a Timeline,
    pub theme: &'a Theme,
    pub size: Size,
}

fn shift(n: &NoteEvent, by: f32) -> NoteEvent {
    NoteEvent { start: n.start + by, end: n.end + by, ..*n }
}

/// Ноты окна [loopT - behind, loopT + ahead] с зацикливанием фрагмента.
pub fn window_notes(midi: &MidiQuery, tl: &Timeline, loop_t: f32, behind: f32, ahead: f32) -> Vec<NoteEvent> {
    let length = tl.fragment_length();
    let start = tl.fragment.start_sec;
    let (lo, hi) = (loop_t - behind, loop_t + ahead);
    if length <= 0.0 {
        return midi.notes_in_window(start + lo, start + hi).iter().map(|n| shift(n, -start)).collect();
    }
    let mut out = Vec::new();
    let (c0, c1) = ((lo / length).floor() as i32, (hi / length).floor() as i32);
    for copy in c0..=c1 {
        let from = lo.max(copy as f32 * length);
        let to = hi.min((copy + 1) as f32 * length);
        if to <= from {
            continue;
        }
        let base = copy as f32 * length;
        for n in midi.notes_in_window(start + (from - base), start + (to - base)) {
            out.push(shift(&n, base - start));
        }
    }
    out
}

fn fraction(sec: f32, extent: f32) -> f32 {
    if extent > 0.0 { (sec / extent).clamp(0.0, 1.0) } else { 0.0 }
}

/// Звук кадра отдельно: кадр ссылается на него.
pub fn sample_at(ctx: &FrameContext, t: f32) -> AudioSample {
    let source = ctx.timeline.source_time(t);
    ctx.analysis.map(|a| a.sample(source)).unwrap_or_default()
}

pub fn build<'a>(t: f32, ctx: &FrameContext<'a>, audio: &'a AudioSample) -> FrameInput<'a> {
    let tl = ctx.timeline;
    let source = tl.source_time(t);
    let loop_t = source - tl.fragment.start_sec;
    let progress_base = ctx.analysis.map_or(tl.fragment.end_sec, |a| a.duration);
    let (behind, ahead) = (DEFAULT_LOOKBEHIND, DEFAULT_LOOKAHEAD);
    FrameInput {
        t,
        loop_t,
        beat: tl.beat_at_source(source),
        bar: tl.bar_at_source(source),
        bpm: tl.bpm,
        audio: AudioFrame { rms: audio.rms, onset: audio.onset, bands: &audio.bands, spectrum: &audio.spectrum },
        midi: MidiFrame {
            active: ctx.midi.map_or(vec![], |m| m.active_at(source).iter().map(|n| shift(n, -tl.fragment.start_sec)).collect()),
            window: ctx.midi.map_or(vec![], |m| window_notes(m, tl, loop_t, behind, ahead)),
            range: ctx.midi.map_or(DEFAULT_RANGE, |m| m.range),
            lookbehind: behind,
            lookahead: ahead,
        },
        wave: WaveFrame {
            progress: fraction(source, progress_base),
            fragment: Span { start: fraction(tl.fragment.start_sec, progress_base), end: fraction(tl.fragment.end_sec, progress_base) },
        },
        theme: ctx.theme,
        size: ctx.size,
    }
}
