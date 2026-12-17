//! Оформление интерфейса: бумага, тушь, тонкие линии и моноширинный шрифт, как у LoopViz.
//! Здесь цвета, шрифты и конструкторы виджетов с готовыми стилями; `view.rs` собирает из них экран.

use iced::border::{self, Border};
use iced::font::{Family, Weight};
use iced::theme::Palette;
use iced::widget::{
    button, checkbox, container, overlay::menu, pick_list, progress_bar, rule, scrollable, slider, text, text_input, Button, Checkbox, Container, PickList,
    Scrollable, Slider, Text, TextInput,
};
use iced::{Background, Color, Element, Font, Length, Padding, Shadow, Theme, Vector};

use crate::app::Message;

pub const PAPER: Color = rgb(0xf4, 0xf1, 0xea);
/// Чуть темнее бумаги: сцена с превью, подложка волны, наведение.
pub const PAPER_DEEP: Color = rgb(0xea, 0xe6, 0xdc);
pub const INK: Color = rgb(0x2a, 0x2a, 0x2e);
pub const MUTED: Color = rgb(0x8a, 0x87, 0x7f);
pub const LINE: Color = rgb(0xcf, 0xca, 0xbd);
pub const ACCENT: Color = rgb(0xff, 0x5e, 0x30);
pub const ACCENT_DEEP: Color = rgb(0xe0, 0x48, 0x1e);
pub const DANGER: Color = rgb(0xc2, 0x36, 0x1f);

/// Размеры текста.
pub const BASE: f32 = 12.0;
pub const SMALL: f32 = 11.0;
pub const TINY: f32 = 10.0;

pub const UI_FONT: Font = Font::with_name("JetBrains Mono");
pub const UI_BOLD: Font = Font { family: Family::Name("JetBrains Mono"), weight: Weight::Bold, ..Font::DEFAULT };
pub const FONT_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/ui/JetBrainsMono-Regular.ttf");
pub const FONT_BOLD: &[u8] = include_bytes!("../../../assets/fonts/ui/JetBrainsMono-Bold.ttf");

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}

fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

fn line(color: Color) -> Border {
    Border { color, width: 1.0, radius: border::Radius::default() }
}

pub fn theme() -> Theme {
    Theme::custom("LoopViz", Palette { background: PAPER, text: INK, primary: INK, success: INK, warning: ACCENT, danger: DANGER })
}

// ---------- текст ----------

pub fn label<'a>(s: impl text::IntoFragment<'a>) -> Text<'a> {
    text(s).size(BASE)
}

/// Подпись поля: приглушённая.
pub fn caption<'a>(s: impl text::IntoFragment<'a>) -> Text<'a> {
    text(s).size(SMALL).color(MUTED)
}

pub fn strong<'a>(s: impl text::IntoFragment<'a>) -> Text<'a> {
    text(s).size(BASE).font(UI_BOLD)
}

pub fn error<'a>(s: impl text::IntoFragment<'a>) -> Text<'a> {
    text(s).size(SMALL).color(DANGER)
}

// ---------- кнопки ----------

/// Текстовая кнопка без рамки: основное действие интерфейса.
pub fn ghost<'a>(s: impl text::IntoFragment<'a>) -> Button<'a, Message> {
    button(text(s).size(BASE).font(UI_BOLD)).padding([3, 6]).style(ghost_style)
}

/// Тихая кнопка: второстепенное действие, приглушённая до наведения.
pub fn quiet<'a>(s: impl text::IntoFragment<'a>) -> Button<'a, Message> {
    button(text(s).size(SMALL)).padding([2, 6]).style(|_, status| {
        let text_color = match status {
            button::Status::Hovered | button::Status::Pressed => INK,
            _ => MUTED,
        };
        button::Style { text_color, ..ghost_style(&Theme::Light, status) }
    })
}

/// Залитая тушью кнопка: главное действие блока.
pub fn solid<'a>(s: impl text::IntoFragment<'a>) -> Button<'a, Message> {
    button(text(s).size(BASE).font(UI_BOLD)).padding([5, 12]).style(solid_style)
}

/// Акцентная кнопка: одно действие на экран (экспорт).
pub fn accent<'a>(s: impl text::IntoFragment<'a>) -> Button<'a, Message> {
    button(text(s).size(BASE).font(UI_BOLD)).padding([6, 12]).style(|_, status| {
        let background = match status {
            button::Status::Hovered | button::Status::Pressed => ACCENT_DEEP,
            button::Status::Disabled => LINE,
            button::Status::Active => ACCENT,
        };
        let text_color = if status == button::Status::Disabled { MUTED } else { Color::WHITE };
        button::Style { background: Some(background.into()), text_color, border: line(Color::TRANSPARENT), shadow: Shadow::default(), snap: true }
    })
}

/// Вкладка сегментного переключателя.
pub fn tab<'a>(s: impl text::IntoFragment<'a>, selected: bool) -> Button<'a, Message> {
    button(text(s).size(SMALL).font(UI_BOLD)).padding([4, 8]).style(move |_, status| {
        if selected {
            return button::Style { background: Some(INK.into()), text_color: PAPER, border: line(INK), shadow: Shadow::default(), snap: true };
        }
        let (bg, border) = match status {
            button::Status::Hovered | button::Status::Pressed => (PAPER_DEEP, INK),
            _ => (Color::TRANSPARENT, LINE),
        };
        button::Style { background: Some(bg.into()), text_color: INK, border: line(border), shadow: Shadow::default(), snap: true }
    })
}

/// Квадратная кнопка со значком (стрелки порядка зон, очистка слота).
pub fn icon<'a>(s: impl text::IntoFragment<'a>) -> Button<'a, Message> {
    button(text(s).size(BASE).font(UI_BOLD).center()).width(22).height(22).padding(0).style(|_, status| {
        let (bg, border, fg) = match status {
            button::Status::Hovered | button::Status::Pressed => (PAPER_DEEP, INK, INK),
            button::Status::Disabled => (Color::TRANSPARENT, alpha(LINE, 0.6), LINE),
            button::Status::Active => (Color::TRANSPARENT, LINE, INK),
        };
        button::Style { background: Some(bg.into()), text_color: fg, border: line(border), shadow: Shadow::default(), snap: true }
    })
}

/// Строка-заголовок раздела, по щелчку сворачивает раздел.
pub fn section_head<'a>(name: &'a str, open: bool) -> Button<'a, Message> {
    let mark = if open { "−" } else { "+" };
    button(
        iced::widget::row![text(name).size(SMALL).font(UI_BOLD), iced::widget::Space::new().width(Length::Fill), text(mark).size(15).color(MUTED)]
            .align_y(iced::Alignment::Center),
    )
        .width(Length::Fill)
        .padding([6, 0])
        .style(|_, status| {
            let text_color = if matches!(status, button::Status::Hovered | button::Status::Pressed) { ACCENT_DEEP } else { INK };
            button::Style { background: None, text_color, border: line(Color::TRANSPARENT), shadow: Shadow::default(), snap: true }
        })
}

fn ghost_style(_: &Theme, status: button::Status) -> button::Style {
    let (bg, fg) = match status {
        button::Status::Hovered => (PAPER_DEEP, INK),
        button::Status::Pressed => (LINE, INK),
        button::Status::Disabled => (Color::TRANSPARENT, alpha(MUTED, 0.6)),
        button::Status::Active => (Color::TRANSPARENT, INK),
    };
    button::Style { background: Some(bg.into()), text_color: fg, border: line(Color::TRANSPARENT), shadow: Shadow::default(), snap: true }
}

fn solid_style(_: &Theme, status: button::Status) -> button::Style {
    let (bg, fg) = match status {
        button::Status::Hovered | button::Status::Pressed => (ACCENT_DEEP, Color::WHITE),
        button::Status::Disabled => (LINE, MUTED),
        button::Status::Active => (INK, PAPER),
    };
    button::Style { background: Some(bg.into()), text_color: fg, border: line(Color::TRANSPARENT), shadow: Shadow::default(), snap: true }
}

// ---------- поля ----------

pub fn input<'a>(placeholder: &str, value: &str) -> TextInput<'a, Message> {
    text_input(placeholder, value).size(BASE).padding([4, 6]).style(input_style)
}

/// Поле без рамки до наведения: имя проекта в верхней полосе.
pub fn bare_input<'a>(placeholder: &str, value: &str) -> TextInput<'a, Message> {
    text_input(placeholder, value).size(BASE).font(UI_BOLD).padding([4, 6]).style(|t, status| {
        let base = input_style(t, status);
        match status {
            text_input::Status::Active => text_input::Style { border: line(Color::TRANSPARENT), ..base },
            _ => base,
        }
    })
}

fn input_style(_: &Theme, status: text_input::Status) -> text_input::Style {
    let border = match status {
        text_input::Status::Focused { .. } => INK,
        text_input::Status::Hovered => MUTED,
        _ => LINE,
    };
    text_input::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: line(border),
        icon: MUTED,
        placeholder: MUTED,
        value: INK,
        selection: alpha(ACCENT, 0.3),
    }
}

pub fn pick<'a, T, L, V>(options: L, selected: Option<V>, on: impl Fn(T) -> Message + 'a) -> PickList<'a, T, L, V, Message>
where
    T: ToString + PartialEq + Clone + 'a,
    L: std::borrow::Borrow<[T]> + 'a,
    V: std::borrow::Borrow<T> + 'a,
{
    pick_list(options, selected, on)
        .text_size(BASE)
        .padding([4, 6])
        .width(Length::Fill)
        .style(|_, status| {
            let border = match status {
                pick_list::Status::Active => LINE,
                _ => INK,
            };
            pick_list::Style { text_color: INK, placeholder_color: MUTED, handle_color: MUTED, background: Color::TRANSPARENT.into(), border: line(border) }
        })
        .menu_style(|_| menu::Style {
            background: PAPER.into(),
            border: line(INK),
            text_color: INK,
            selected_text_color: PAPER,
            selected_background: INK.into(),
            shadow: Shadow { color: alpha(INK, 0.18), offset: Vector::new(0.0, 4.0), blur_radius: 12.0 },
        })
}

pub fn check<'a>(name: impl text::IntoFragment<'a>, value: bool) -> Checkbox<'a, Message> {
    checkbox(value).label(name).text_size(BASE).size(13).spacing(8).style(|_, status| {
        let (checked, hovered) = match status {
            checkbox::Status::Active { is_checked } => (is_checked, false),
            checkbox::Status::Hovered { is_checked } => (is_checked, true),
            checkbox::Status::Disabled { is_checked } => (is_checked, false),
        };
        let fill = match (checked, hovered) {
            (true, false) => INK,
            (true, true) => ACCENT_DEEP,
            (false, true) => PAPER_DEEP,
            (false, false) => Color::TRANSPARENT,
        };
        checkbox::Style {
            background: fill.into(),
            icon_color: PAPER,
            border: line(if hovered && !checked { INK } else if checked { fill } else { MUTED }),
            text_color: Some(INK),
        }
    })
}

/// Ползунок: тонкая линия, слева от ручки тушь, справа линия бумаги; ручка — кольцо.
pub fn slide<'a>(range: std::ops::RangeInclusive<f32>, value: f32, on: impl Fn(f32) -> Message + 'a) -> Slider<'a, f32, Message> {
    slider(range, value, on).height(14).style(|_, status| {
        let handle = match status {
            slider::Status::Active => INK,
            _ => ACCENT_DEEP,
        };
        slider::Style {
            rail: slider::Rail { backgrounds: (INK.into(), LINE.into()), width: 2.0, border: border::rounded(1) },
            handle: slider::Handle { shape: slider::HandleShape::Circle { radius: 6.0 }, background: handle.into(), border_width: 2.0, border_color: PAPER },
        }
    })
}

pub fn progress<'a>(value: f32) -> iced::widget::ProgressBar<'a> {
    progress_bar(0.0..=1.0, value).girth(4).style(|_| progress_bar::Style { background: LINE.into(), bar: ACCENT.into(), border: line(Color::TRANSPARENT) })
}

pub fn hline<'a>() -> rule::Rule<'a> {
    rule::horizontal(1).style(|_| rule::Style { color: LINE, radius: border::Radius::default(), fill_mode: rule::FillMode::Full, snap: true })
}

// ---------- контейнеры ----------

/// Вертикальная прокрутка с тонкой полосой.
pub fn scroll<'a>(content: impl Into<Element<'a, Message>>) -> Scrollable<'a, Message> {
    scrollable(content)
        .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(6).scroller_width(4).margin(2)))
        .height(Length::Fill)
        .style(|_, status| {
            let active = matches!(status, scrollable::Status::Hovered { is_vertical_scrollbar_hovered: true, .. } | scrollable::Status::Dragged { .. });
            let rail = scrollable::Rail {
                background: None,
                border: line(Color::TRANSPARENT),
                scroller: scrollable::Scroller { background: (if active { MUTED } else { alpha(LINE, 0.9) }).into(), border: border::rounded(2) },
            };
            scrollable::Style {
                container: container::Style::default(),
                vertical_rail: rail,
                horizontal_rail: rail,
                gap: None,
                auto_scroll: scrollable::AutoScroll { background: PAPER.into(), border: line(LINE), shadow: Shadow::default(), icon: INK },
            }
        })
}

/// Панель с линией по одной стороне.
pub enum Edge {
    Right,
    Left,
    Top,
    Bottom,
}

pub fn panel<'a>(content: impl Into<Element<'a, Message>>, edge: Edge) -> Container<'a, Message> {
    let edge_line = container(iced::widget::Space::new()).style(|_| container::Style::default().background(LINE));
    let body: Element<'a, Message> = match edge {
        Edge::Right => iced::widget::row![container(content).width(Length::Fill).height(Length::Fill), edge_line.width(1).height(Length::Fill)].into(),
        Edge::Left => iced::widget::row![edge_line.width(1).height(Length::Fill), container(content).width(Length::Fill).height(Length::Fill)].into(),
        Edge::Top => iced::widget::column![edge_line.height(1).width(Length::Fill), container(content).width(Length::Fill).height(Length::Fill)].into(),
        Edge::Bottom => iced::widget::column![container(content).width(Length::Fill).height(Length::Fill), edge_line.height(1).width(Length::Fill)].into(),
    };
    container(body).style(|_| container::Style::default().background(PAPER))
}

/// Сцена с превью: темнее бумаги, чтобы кадр читался как лист на столе.
pub fn stage<'a>(content: impl Into<Element<'a, Message>>) -> Container<'a, Message> {
    container(content).center(Length::Fill).style(|_| container::Style::default().background(PAPER_DEEP))
}

/// Тонкая рамка вокруг превью с мягкой тенью.
pub fn sheet<'a>(content: impl Into<Element<'a, Message>>) -> Container<'a, Message> {
    container(content).padding(1).style(|_| container::Style {
        border: line(LINE),
        shadow: Shadow { color: alpha(INK, 0.16), offset: Vector::new(0.0, 6.0), blur_radius: 24.0 },
        background: Some(PAPER.into()),
        ..container::Style::default()
    })
}

/// Цветная плашка (образцы цветов темы).
pub fn chip<'a>(color: Color) -> Container<'a, Message> {
    container(iced::widget::Space::new()).height(18).width(Length::Fill).style(move |_| container::Style {
        background: Some(color.into()),
        border: line(alpha(INK, 0.15)),
        ..container::Style::default()
    })
}

/// Маленький квадрат-индикатор (несохранённые изменения).
pub fn dot<'a>(color: Color) -> Container<'a, Message> {
    container(iced::widget::Space::new()).width(7).height(7).style(move |_| container::Style::default().background(color))
}

pub fn pad(v: f32, h: f32) -> Padding {
    Padding { top: v, bottom: v, left: h, right: h }
}
