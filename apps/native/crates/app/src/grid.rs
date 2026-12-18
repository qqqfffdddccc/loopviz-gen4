//! Слой проверки вёрстки поверх окна (Ctrl+Shift+G или LOOPVIZ_GRID=1): базовая сетка 8 px,
//! края колонок, внутренние отступы панелей и оси превью. Рисуется холстом iced и мышь не перехватывает.

use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme};

use crate::app::Message;
use crate::style;

/// Вертикальная направляющая: x и подпись.
pub struct Guide {
    pub x: f32,
    pub label: String,
    /// Край колонки (сплошная) или отступ внутри неё (пунктир).
    pub edge: bool,
}

pub struct GridOverlay {
    pub guides: Vec<Guide>,
    /// Горизонтальные края полос: верхняя полоса, транспорт.
    pub rows: Vec<(f32, String)>,
    /// Прямоугольник превью: его края и центр.
    pub preview: Option<Rectangle>,
    /// Служебная строка (FPS превью): здесь, а не в интерфейсе.
    pub note: String,
}

const BASE: f32 = 8.0;

impl canvas::Program<Message> for GridOverlay {
    type State = ();

    fn draw(&self, _state: &(), renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        let cyan = Color::from_rgba8(0x00, 0x77, 0xcc, 0.10);
        let cyan_strong = Color::from_rgba8(0x00, 0x77, 0xcc, 0.22);
        let magenta = Color::from_rgb8(0xe0, 0x00, 0x7a);
        // Базовая сетка: линия каждые 8 px, каждая третья (24 px) ярче.
        let mut y = 0.0;
        let mut i = 0;
        while y < h {
            frame.fill_rectangle(Point::new(0.0, y), Size::new(w, 1.0), if i % 3 == 0 { cyan_strong } else { cyan });
            y += BASE;
            i += 1;
        }
        for g in &self.guides {
            let stroke = if g.edge {
                Stroke::default().with_color(magenta).with_width(1.0)
            } else {
                Stroke { line_dash: canvas::LineDash { segments: &[4.0, 3.0], offset: 0 }, ..Stroke::default().with_color(Color { a: 0.8, ..magenta }).with_width(1.0) }
            };
            frame.stroke(&Path::line(Point::new(g.x + 0.5, 0.0), Point::new(g.x + 0.5, h)), stroke);
            frame.fill_text(canvas::Text { content: g.label.clone(), position: Point::new(g.x + 3.0, h - 14.0), color: magenta, size: style::TINY.into(), font: style::UI_BOLD, ..canvas::Text::default() });
        }
        for (y, label) in &self.rows {
            frame.stroke(&Path::line(Point::new(0.0, y + 0.5), Point::new(w, y + 0.5)), Stroke::default().with_color(magenta).with_width(1.0));
            frame.fill_text(canvas::Text { content: label.clone(), position: Point::new(w - 120.0, y + 3.0), color: magenta, size: style::TINY.into(), font: style::UI_BOLD, ..canvas::Text::default() });
        }
        if let Some(p) = self.preview {
            let s = Stroke { line_dash: canvas::LineDash { segments: &[2.0, 3.0], offset: 0 }, ..Stroke::default().with_color(Color::from_rgb8(0x1a, 0x8a, 0x3a)).with_width(1.0) };
            for x in [p.x, p.x + p.width, p.x + p.width / 2.0] {
                frame.stroke(&Path::line(Point::new(x + 0.5, 0.0), Point::new(x + 0.5, h)), s);
            }
        }
        let chip = Size::new(self.note.chars().count() as f32 * 6.6 + 16.0, 20.0);
        let at = self.guides.iter().find(|g| g.edge).map_or(8.0, |g| g.x + 8.0);
        let top = self.rows.first().map_or(8.0, |r| r.0 + 8.0);
        frame.fill_rectangle(Point::new(at, top), chip, style::p().ink);
        frame.fill_text(canvas::Text { content: self.note.clone(), position: Point::new(at + 8.0, top + 10.0), color: style::p().paper, size: style::TINY.into(), font: style::NUM, align_y: iced::alignment::Vertical::Center, ..canvas::Text::default() });
        vec![frame.into_geometry()]
    }
}
