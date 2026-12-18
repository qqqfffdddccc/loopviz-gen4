//! Волна источника внизу окна: пики всего файла, сетка тактов, фрагмент с ручками и плейхед.
//! Протяжка по волне выделяет новый фрагмент, протяжка за край двигает только этот край,
//! щелчок перематывает. Привязка к тактам видна уже во время протяжки.

use std::sync::Arc;

use iced::mouse;
use iced::widget::canvas::{self, Event, Frame, Geometry};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme};

use crate::style;

#[derive(Clone, Debug)]
pub enum WaveMessage {
    /// Начало и конец фрагмента в секундах файла.
    Select(f32, f32),
    /// Перемотка: время файла.
    Seek(f32),
}

pub struct Waveform {
    pub peaks: Option<Arc<Vec<f32>>>,
    pub duration: f32,
    pub fragment: (f32, f32),
    /// Время файла под плейхедом.
    pub playhead: f32,
    /// Длина такта в секундах: сетка и привязка.
    pub bar: f32,
    pub snap: bool,
    /// Идёт разбор файла.
    pub loading: bool,
}

/// Расстояние до края фрагмента, на котором его можно взять, в пикселях.
const GRAB: f32 = 7.0;

#[derive(Clone, Copy)]
enum Drag {
    /// Новое выделение: откуда и докуда тянут.
    New { from: f32, to: f32 },
    /// Перенос края: неподвижный край и тот, что тянут.
    Edge { fixed: f32, moving: f32 },
}

#[derive(Default)]
pub struct DragState {
    drag: Option<Drag>,
}

impl Waveform {
    fn time_at(&self, x: f32, bounds: Rectangle) -> f32 {
        ((x - bounds.x) / bounds.width.max(1.0)).clamp(0.0, 1.0) * self.duration
    }

    fn x_of(&self, t: f32, w: f32) -> f32 {
        t / self.duration.max(1e-3) * w
    }

    fn snapped(&self, t: f32) -> f32 {
        if self.snap && self.bar > 0.0 {
            ((t / self.bar).round() * self.bar).clamp(0.0, self.duration)
        } else {
            t
        }
    }

    /// Край фрагмента под курсором: 0 — начало, 1 — конец.
    fn edge_at(&self, x: f32, w: f32) -> Option<usize> {
        let (a, b) = self.fragment;
        let (xa, xb) = (self.x_of(a, w), self.x_of(b, w));
        let (da, db) = ((x - xa).abs(), (x - xb).abs());
        if da.min(db) > GRAB {
            return None;
        }
        Some(if da <= db { 0 } else { 1 })
    }

    /// Фрагмент, каким его увидят после отпускания.
    fn shown(&self, state: &DragState) -> (f32, f32) {
        match state.drag {
            Some(Drag::New { from, to }) => {
                let (a, b) = (from.min(to), from.max(to));
                (self.snapped(a), self.snapped(b))
            }
            Some(Drag::Edge { fixed, moving }) => {
                let m = self.snapped(moving);
                (fixed.min(m), fixed.max(m))
            }
            None => self.fragment,
        }
    }
}

impl canvas::Program<WaveMessage> for Waveform {
    type State = DragState;

    fn update(&self, state: &mut DragState, event: &Event, bounds: Rectangle, cursor: mouse::Cursor) -> Option<canvas::Action<WaveMessage>> {
        if self.duration <= 0.0 || self.peaks.is_none() {
            return None;
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let t = self.time_at(p.x + bounds.x, bounds);
                state.drag = Some(match self.edge_at(p.x, bounds.width) {
                    Some(0) => Drag::Edge { fixed: self.fragment.1, moving: t },
                    Some(_) => Drag::Edge { fixed: self.fragment.0, moving: t },
                    None => Drag::New { from: t, to: t },
                });
                Some(canvas::Action::request_redraw().and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) if state.drag.is_some() => {
                let t = self.time_at(position.x, bounds);
                match state.drag.as_mut() {
                    Some(Drag::New { to, .. }) => *to = t,
                    Some(Drag::Edge { moving, .. }) => *moving = t,
                    None => {}
                }
                Some(canvas::Action::request_redraw())
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let drag = state.drag.take()?;
                let (a, b) = match drag {
                    Drag::New { from, to } => (from.min(to), from.max(to)),
                    Drag::Edge { fixed, moving } => (fixed.min(moving), fixed.max(moving)),
                };
                // Короткая протяжка без захвата края — это щелчок: перемотка.
                if let Drag::New { from, .. } = drag {
                    if (b - a) / self.duration * bounds.width < 4.0 {
                        return Some(canvas::Action::publish(WaveMessage::Seek(from)).and_capture());
                    }
                }
                Some(canvas::Action::publish(WaveMessage::Select(a, b)).and_capture())
            }
            _ => None,
        }
    }

    fn draw(&self, state: &DragState, renderer: &Renderer, _theme: &Theme, bounds: Rectangle, cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        let Some(peaks) = &self.peaks else {
            frame.fill_text(canvas::Text {
                content: if self.loading { "РАЗБИРАЮ ЗВУК…" } else { "ЗДЕСЬ ПОЯВИТСЯ ВОЛНА: ДОБАВЬТЕ АУДИО" }.into(),
                position: Point::new(w / 2.0, h / 2.0),
                color: style::p().muted,
                size: style::SMALL.into(),
                font: style::UI_FONT,
                align_x: iced::advanced::text::Alignment::Center,
                align_y: iced::alignment::Vertical::Center,
                ..canvas::Text::default()
            });
            return vec![frame.into_geometry()];
        };
        let (f0, f1) = self.shown(state);
        // Сетка тактов, если такты не слишком частые.
        if self.bar > 0.0 && self.x_of(self.bar, w) >= 6.0 {
            let mut t = 0.0;
            while t <= self.duration {
                let x = self.x_of(t, w).round() + 0.5;
                frame.fill_rectangle(Point::new(x, 0.0), Size::new(1.0, h), Color { a: 0.55, ..style::p().line });
                t += self.bar;
            }
        }
        frame.fill_rectangle(Point::new(self.x_of(f0, w), 0.0), Size::new((self.x_of(f1, w) - self.x_of(f0, w)).max(1.0), h), Color { a: 0.08, ..style::p().accent });
        // Столбики: на каждый пиксель берутся крайние значения пиков.
        let points = peaks.len() / 2;
        let cols = w.max(1.0) as usize;
        let mid = h / 2.0;
        for c in 0..cols {
            let a = c * points / cols;
            let b = ((c + 1) * points / cols).max(a + 1).min(points);
            let (mut lo, mut hi) = (0.0f32, 0.0f32);
            for i in a..b {
                lo = lo.min(peaks[i * 2]);
                hi = hi.max(peaks[i * 2 + 1]);
            }
            let x = c as f32;
            let t = x / w * self.duration;
            // Волна тушью: акцент остаётся краям фрагмента, а не всей площади.
            let color = if t >= f0 && t <= f1 { Color { a: 0.8, ..style::p().ink } } else { Color { a: 0.28, ..style::p().ink } };
            frame.fill_rectangle(Point::new(x, mid - hi * mid * 0.86), Size::new(1.0, ((hi - lo) * mid * 0.86).max(1.0)), color);
        }
        // Края фрагмента: линия и ручки; край под курсором толще.
        let hover = cursor.position_in(bounds).and_then(|p| if state.drag.is_none() { self.edge_at(p.x, w) } else { None });
        for (i, t) in [f0, f1].into_iter().enumerate() {
            let x = self.x_of(t, w).round();
            let wide = if hover == Some(i) || matches!(state.drag, Some(Drag::Edge { .. })) { 3.0 } else { 2.0 };
            frame.fill_rectangle(Point::new(x - wide / 2.0, 0.0), Size::new(wide, h), style::p().accent_deep);
            let grip = Size::new(9.0, 14.0);
            let gx = if i == 0 { x } else { x - grip.width };
            frame.fill_rectangle(Point::new(gx, 0.0), grip, style::p().accent_deep);
            frame.fill_rectangle(Point::new(gx, h - grip.height), grip, style::p().accent_deep);
        }
        let px = self.x_of(self.playhead, w).round();
        frame.fill_rectangle(Point::new(px - 0.5, 0.0), Size::new(1.5, h), style::p().ink);
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, state: &DragState, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if self.peaks.is_none() {
            return mouse::Interaction::default();
        }
        match state.drag {
            Some(Drag::Edge { .. }) => return mouse::Interaction::ResizingHorizontally,
            Some(Drag::New { .. }) => return mouse::Interaction::Crosshair,
            None => {}
        }
        match cursor.position_in(bounds) {
            Some(p) if self.edge_at(p.x, bounds.width).is_some() => mouse::Interaction::ResizingHorizontally,
            Some(_) => mouse::Interaction::Crosshair,
            None => mouse::Interaction::default(),
        }
    }
}
