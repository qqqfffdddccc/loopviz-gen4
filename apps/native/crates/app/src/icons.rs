//! Набор значков интерфейса: одна геометрия (сетка 24, линия 2 — при 16 px это 1,33 px, прямые концы и углы),
//! один цвет из темы. Рисуются виджетом `svg` iced, поэтому не зависят от системных шрифтов.

use std::sync::OnceLock;

use iced::widget::svg::{self, Svg};
use iced::Color;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Plus,
    Undo,
    Redo,
    Up,
    Down,
    Close,
    ChevronDown,
    ChevronUp,
    Expand,
    Collapse,
    Refresh,
    Folder,
    Reset,
    External,
    Sun,
    Moon,
    Auto,
}

const ALL: [Icon; 17] = [
    Icon::Plus,
    Icon::Undo,
    Icon::Redo,
    Icon::Up,
    Icon::Down,
    Icon::Close,
    Icon::ChevronDown,
    Icon::ChevronUp,
    Icon::Expand,
    Icon::Collapse,
    Icon::Refresh,
    Icon::Folder,
    Icon::Reset,
    Icon::External,
    Icon::Sun,
    Icon::Moon,
    Icon::Auto,
];

fn path(i: Icon) -> &'static str {
    match i {
        Icon::Plus => "M12 5v14M5 12h14",
        Icon::Undo => "M9 15L4 10l5-5M4 10h11a5 5 0 0 1 0 10h-4",
        Icon::Redo => "M15 15l5-5-5-5M20 10H9a5 5 0 0 0 0 10h4",
        Icon::Up => "M12 20V5M6 11l6-6 6 6",
        Icon::Down => "M12 4v15M18 13l-6 6-6-6",
        Icon::Close => "M6 6l12 12M18 6L6 18",
        Icon::ChevronDown => "M6 9l6 6 6-6",
        Icon::ChevronUp => "M6 15l6-6 6 6",
        Icon::Expand => "M14 4h6v6M10 20H4v-6M20 4l-7 7M4 20l7-7",
        Icon::Collapse => "M4 14h6v6M20 10h-6V4M14 10l7-7M3 21l7-7",
        Icon::Refresh => "M20 12a8 8 0 1 1-2.3-5.7L20 8.6M20 3v5.6h-5.6",
        Icon::Folder => "M3 5h6l2 2h10v12H3z",
        Icon::Reset => "M4 12a8 8 0 1 0 2.3-5.7L4 8.6M4 3v5.6h5.6",
        Icon::External => "M14 4h6v6M10 14L20 4M18 13v7H4V6h7",
        Icon::Sun => "M12 8a4 4 0 1 0 0 8a4 4 0 1 0 0-8zM12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1L7 17M17 7l2.1-2.1",
        Icon::Moon => "M20 14.5A8.5 8.5 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z",
        Icon::Auto => "M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18zM12 3v18M12 7h4M12 11h6M12 15h5",
    }
}

fn handles() -> &'static Vec<svg::Handle> {
    static H: OnceLock<Vec<svg::Handle>> = OnceLock::new();
    H.get_or_init(|| {
        ALL.iter()
            .map(|i| {
                let doc = format!(
                    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="square" stroke-linejoin="miter"><path d="{}"/></svg>"##,
                    path(*i)
                );
                svg::Handle::from_memory(doc.into_bytes())
            })
            .collect()
    })
}

/// Значок нужного размера и цвета.
pub fn icon<'a>(i: Icon, size: f32, color: Color) -> Svg<'a> {
    let idx = ALL.iter().position(|x| *x == i).unwrap_or(0);
    iced::widget::svg(handles()[idx].clone()).width(size).height(size).style(move |_, _| svg::Style { color: Some(color) })
}
