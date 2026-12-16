//! Волна источника внизу окна: пики всего файла, выделенный фрагмент и плейхед.
//! Протяжка мышью выделяет фрагмент (с привязкой к тактам в update), щелчок перематывает внутри фрагмента.

use std::sync::Arc;

use iced::mouse;
use iced::widget::canvas::{self, Event, Frame, Geometry, Path, Stroke};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme};

#[derive(Clone, Debug)]
pub enum WaveMessage {
    /// Начало и конец фрагмента в секундах файла.
    Select(f32, f32),
    /// Время файла в секундах.
    Seek(f32),
}

pub struct Waveform {
    pub peaks: Option<Arc<Vec<f32>>>,
    pub duration: f32,
    pub fragment: (f32, f32),
    /// Время файла под плейхедом.
    pub playhead: f32,
    pub accent: Color,
    pub ink: Color,
}

#[derive(Default)]
pub struct DragState {
    from: Option<f32>,
    to: Option<f32>,
}

impl Waveform {
    fn time_at(&self, x: f32, bounds: Rectangle) -> f32 {
        ((x - bounds.x) / bounds.width.max(1.0)).clamp(0.0, 1.0) * self.duration
    }
}

impl canvas::Program<WaveMessage> for Waveform {
    type State = DragState;

    fn update(&self, state: &mut DragState, event: &Event, bounds: Rectangle, cursor: mouse::Cursor) -> Option<canvas::Action<WaveMessage>> {
        if self.duration <= 0.0 {
            return None;
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let t = self.time_at(p.x + bounds.x, bounds);
                state.from = Some(t);
                state.to = Some(t);
                Some(canvas::Action::request_redraw().and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) if state.from.is_some() => {
                state.to = Some(self.time_at(position.x, bounds));
                Some(canvas::Action::request_redraw())
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let (from, to) = (state.from.take()?, state.to.take()?);
                // Короткая протяжка — это щелчок: перемотка.
                let px = (to - from).abs() / self.duration * bounds.width;
                let msg = if px < 4.0 { WaveMessage::Seek(from) } else { WaveMessage::Select(from.min(to), from.max(to)) };
                Some(canvas::Action::publish(msg).and_capture())
            }
            _ => None,
        }
    }

    fn draw(&self, state: &DragState, renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), Color::from_rgb8(0x1b, 0x1b, 0x1d));
        let Some(peaks) = &self.peaks else {
            return vec![frame.into_geometry()];
        };
        let x_of = |t: f32| t / self.duration.max(1e-3) * w;
        let (f0, f1) = match (state.from, state.to) {
            (Some(a), Some(b)) => (a.min(b), a.max(b)),
            _ => self.fragment,
        };
        frame.fill_rectangle(Point::new(x_of(f0), 0.0), Size::new((x_of(f1) - x_of(f0)).max(1.0), h), Color { a: 0.18, ..self.accent });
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
            let color = if t >= f0 && t <= f1 { self.accent } else { Color { a: 0.45, ..self.ink } };
            frame.fill_rectangle(Point::new(x, mid - hi * mid * 0.9), Size::new(1.0, ((hi - lo) * mid * 0.9).max(1.0)), color);
        }
        for t in [f0, f1] {
            frame.stroke(&Path::line(Point::new(x_of(t), 0.0), Point::new(x_of(t), h)), Stroke::default().with_color(self.accent).with_width(1.5));
        }
        let px = x_of(self.playhead);
        frame.stroke(&Path::line(Point::new(px, 0.0), Point::new(px, h)), Stroke::default().with_color(Color::WHITE).with_width(1.0));
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, _state: &DragState, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if cursor.is_over(bounds) && self.peaks.is_some() { mouse::Interaction::Crosshair } else { mouse::Interaction::default() }
    }
}
