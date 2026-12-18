//! Слой поверх превью: подсвечивает зону под курсором и по щелчку открывает её во вкладке инспектора,
//! двойной щелчок разворачивает превью. Ошибки модов пишутся прямо в их зоне.

use std::time::{Duration, Instant};

use iced::mouse;
use iced::widget::canvas::{self, Event, Frame, Geometry, Path, Stroke};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme};
use loopviz_core::layout::{Layout, Slot};

use crate::app::Message;
use crate::style;

pub struct ZoneOverlay {
    pub layout: Layout,
    /// Отступ между зонами, доля высоты кадра.
    pub gap: f32,
    /// Есть ли текстовый слой (заголовок в левом верхнем углу).
    pub text_layer: bool,
    pub errors: Vec<(Slot, String)>,
}

#[derive(Default)]
pub struct HoverState {
    hovered: Option<Slot>,
    last_click: Option<Instant>,
}

impl ZoneOverlay {
    fn zones(&self, size: Size) -> Vec<(Slot, Rectangle)> {
        let mut out = Vec::new();
        // Заголовок текстового слоя живёт в левом верхнем углу кадра: его можно взять отдельно от зоны под ним.
        if self.text_layer {
            out.push((Slot::Overlay, Rectangle::new(Point::ORIGIN, Size::new(size.width * 0.5, size.height * 0.12))));
        }
        for r in self.layout.slot_rects(size.width, size.height, self.gap * size.height) {
            out.push((r.slot, Rectangle::new(Point::new(r.rect.x, r.rect.y), Size::new(r.rect.w, r.rect.h))));
        }
        out
    }

    fn zone_at(&self, p: Point, size: Size) -> Option<(Slot, Rectangle)> {
        self.zones(size).into_iter().find(|(_, r)| r.contains(p))
    }
}

impl canvas::Program<Message> for ZoneOverlay {
    type State = HoverState;

    fn update(&self, state: &mut HoverState, event: &Event, bounds: Rectangle, cursor: mouse::Cursor) -> Option<canvas::Action<Message>> {
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft) => {
                let hovered = cursor.position_in(bounds).and_then(|p| self.zone_at(p, bounds.size())).map(|(s, _)| s);
                if hovered != state.hovered {
                    state.hovered = hovered;
                    return Some(canvas::Action::request_redraw());
                }
                None
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let now = Instant::now();
                if state.last_click.is_some_and(|t| now.duration_since(t) < Duration::from_millis(350)) {
                    state.last_click = None;
                    return Some(canvas::Action::publish(Message::ToggleFocus).and_capture());
                }
                state.last_click = Some(now);
                let (slot, _) = self.zone_at(p, bounds.size())?;
                Some(canvas::Action::publish(Message::SelectSlot(slot)).and_capture())
            }
            _ => None,
        }
    }

    fn draw(&self, state: &HoverState, renderer: &Renderer, _theme: &Theme, bounds: Rectangle, cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let size = bounds.size();
        let zones = self.zones(size);
        for (slot, err) in &self.errors {
            let rect = zones.iter().find(|(s, _)| s == slot).map(|(_, r)| *r).unwrap_or(Rectangle::new(Point::ORIGIN, size));
            let box_h = 64.0f32.min(rect.height - 8.0).max(24.0);
            let top = Point::new(rect.x + 8.0, rect.y + (rect.height - box_h) / 2.0);
            frame.fill_rectangle(top, Size::new(rect.width - 16.0, box_h), Color { a: 0.92, ..style::p().paper });
            frame.stroke(&Path::rectangle(top, Size::new(rect.width - 16.0, box_h)), Stroke::default().with_color(style::p().danger).with_width(1.0));
            frame.fill_text(canvas::Text {
                content: format!("{}: ошибка мода\n{}", slot.label(), err.chars().take(160).collect::<String>()),
                position: Point::new(top.x + 8.0, top.y + 6.0),
                max_width: rect.width - 32.0,
                color: style::p().danger,
                size: style::TINY.into(),
                font: style::UI_FONT,
                ..canvas::Text::default()
            });
        }
        if cursor.position_in(bounds).is_some() {
            if let Some((slot, r)) = state.hovered.and_then(|h| zones.iter().find(|(s, _)| *s == h).copied()) {
                let inset = Rectangle::new(Point::new(r.x + 1.0, r.y + 1.0), Size::new(r.width - 2.0, r.height - 2.0));
                frame.stroke(&Path::rectangle(inset.position(), inset.size()), Stroke::default().with_color(style::p().accent_deep).with_width(2.0));
                let label = format!("{} · ЩЕЛЧОК — НАСТРОИТЬ", slot.label());
                let chip = Size::new(label.chars().count() as f32 * 6.2 + 12.0, 18.0);
                frame.fill_rectangle(Point::new(r.x + 2.0, r.y + 2.0), chip, style::p().ink);
                frame.fill_text(canvas::Text {
                    content: label,
                    position: Point::new(r.x + 8.0, r.y + 2.0 + chip.height / 2.0),
                    color: style::p().paper,
                    size: style::TINY.into(),
                    font: style::UI_BOLD,
                    align_y: iced::alignment::Vertical::Center,
                    ..canvas::Text::default()
                });
            }
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, state: &HoverState, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if cursor.is_over(bounds) && state.hovered.is_some() { mouse::Interaction::Pointer } else { mouse::Interaction::default() }
    }
}
