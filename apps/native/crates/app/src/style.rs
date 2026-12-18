//! Оформление интерфейса по швейцарским правилам: одна сетка 8 px, четыре кегля, два размера контролов,
//! бумага и тушь с одним акцентом, нулевые радиусы, одна тень. Все размеры и цвета — токены отсюда;
//! `view.rs` собирает экран только из этих конструкторов. Проверка: Ctrl+Shift+G (сетка и направляющие).

use iced::border::{self, Border};
use iced::font::{Family, Weight};
use iced::theme::Palette;
use iced::widget::text::LineHeight;
use iced::widget::{
    button, checkbox, column, container, overlay::menu, pick_list, progress_bar, rich_text, row, rule, scrollable, slider, span, text, text_input, Button, Checkbox, Container,
    PickList, Scrollable, Slider, Space, Text, TextInput,
};
use iced::{Alignment, Background, Color, Element, Font, Length, Padding, Shadow, Theme, Vector};

use crate::app::Message;
use crate::icons::{icon as svg_icon, Icon};

// ---------- цвет: 60 бумага · 30 тушь и серый · 10 акцент ----------

/// Палитра одной темы. Роли те же в светлой и тёмной: бумага — фон, тушь — текст и линии, акцент — смысл.
#[derive(Clone, Copy, Debug)]
pub struct Pal {
    /// Фон панелей.
    pub paper: Color,
    /// Сцена с превью и подложка волны: отступает назад.
    pub stage: Color,
    /// Наведение, фокус поля, открытый список.
    pub hover: Color,
    /// Текст и линии.
    pub ink: Color,
    pub ink_hover: Color,
    pub ink_press: Color,
    /// Подписи (≥ 4,5 : 1 к бумаге).
    pub muted: Color,
    /// Неактивное и незаполненная часть ползунка (≥ 3 : 1).
    pub faint: Color,
    pub line: Color,
    /// Акцент ролика: края фрагмента.
    pub accent: Color,
    pub accent_deep: Color,
    /// Главное действие (экспорт) и текст на нём.
    pub action: Color,
    pub action_deep: Color,
    pub action_press: Color,
    pub on_action: Color,
    /// Ошибка: отличается и формой (полоса, слово «Ошибка»).
    pub danger: Color,
    pub success: Color,
    pub scrim: Color,
    pub shadow: Color,
}

/// Светлая: бумага и тушь.
pub const LIGHT: Pal = Pal {
    paper: rgb(0xf4, 0xf1, 0xea),
    stage: rgb(0xea, 0xe6, 0xdc),
    hover: rgb(0xea, 0xe6, 0xdc),
    ink: rgb(0x2a, 0x2a, 0x2e),
    ink_hover: rgb(0x44, 0x44, 0x4a),
    ink_press: rgb(0x11, 0x11, 0x14),
    muted: rgb(0x66, 0x63, 0x5a),
    faint: rgb(0x8a, 0x87, 0x7f),
    line: rgb(0xcf, 0xca, 0xbd),
    accent: rgb(0xff, 0x5e, 0x30),
    accent_deep: rgb(0xe0, 0x48, 0x1e),
    action: rgb(0xc2, 0x41, 0x0c),
    action_deep: rgb(0x9a, 0x34, 0x12),
    action_press: rgb(0x7c, 0x2a, 0x0e),
    on_action: rgb(0xff, 0xff, 0xff),
    danger: rgb(0xb4, 0x2a, 0x16),
    success: rgb(0x2f, 0x6b, 0x3a),
    scrim: Color { r: 0.165, g: 0.165, b: 0.18, a: 0.35 },
    shadow: Color { r: 0.165, g: 0.165, b: 0.18, a: 0.16 },
};

/// Тёмная: тёплый уголь вместо бумаги, бумажный цвет вместо туши. Контраст: текст 14 : 1, подписи 6,9 : 1,
/// неактивное 3,8 : 1, тёмный текст на оранжевой кнопке 6 : 1 (белый на ярком оранжевом нормы не даёт).
pub const DARK: Pal = Pal {
    paper: rgb(0x1c, 0x1b, 0x19),
    stage: rgb(0x14, 0x14, 0x12),
    hover: rgb(0x2b, 0x2a, 0x27),
    ink: rgb(0xec, 0xe8, 0xdf),
    ink_hover: rgb(0xd4, 0xd0, 0xc6),
    ink_press: rgb(0xff, 0xff, 0xff),
    muted: rgb(0xa8, 0xa3, 0x99),
    faint: rgb(0x7a, 0x76, 0x6e),
    line: rgb(0x3a, 0x38, 0x34),
    accent: rgb(0xff, 0x6a, 0x3d),
    accent_deep: rgb(0xff, 0x84, 0x57),
    action: rgb(0xff, 0x6a, 0x3d),
    action_deep: rgb(0xff, 0x8a, 0x63),
    action_press: rgb(0xff, 0xa5, 0x85),
    on_action: rgb(0x1c, 0x1b, 0x19),
    danger: rgb(0xff, 0x6b, 0x78),
    success: rgb(0x86, 0xc9, 0x8a),
    scrim: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.6 },
    shadow: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.5 },
};

static DARK_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Включает тёмную или светлую палитру; вид перерисуется со следующим кадром.
pub fn set_dark(dark: bool) {
    DARK_MODE.store(dark, std::sync::atomic::Ordering::Relaxed);
}

pub fn is_dark() -> bool {
    DARK_MODE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Текущая палитра.
pub fn p() -> &'static Pal {
    if is_dark() { &DARK } else { &LIGHT }
}

// ---------- сетка и ритм ----------

/// Шкала отступов: 4 · 8 · 12 · 16 · 24 · 32 · 48.
pub const S1: f32 = 4.0;
pub const S2: f32 = 8.0;
pub const S3: f32 = 12.0;
pub const S4: f32 = 16.0;
pub const S6: f32 = 24.0;
#[allow(dead_code)]
pub const S8: f32 = 32.0;
#[allow(dead_code)]
pub const S12: f32 = 48.0;
/// Высота контролов в панелях и в верхней полосе с окнами.
pub const H_SM: f32 = 24.0;
pub const H_LG: f32 = 32.0;

// ---------- типографика: 11/16 · 13/20 · 16/24 · 24/32 ----------

pub const T_LABEL: f32 = 11.0;
pub const T_BODY: f32 = 13.0;
pub const T_TITLE: f32 = 16.0;
pub const T_DISPLAY: f32 = 24.0;
/// Старые имена для холстов (волна, слой зон, сетка).
pub const SMALL: f32 = T_LABEL;
pub const TINY: f32 = T_LABEL;

const fn lh(px: f32) -> LineHeight {
    LineHeight::Absolute(iced::Pixels(px))
}

pub const UI_FONT: Font = Font::with_name("IBM Plex Sans");
pub const UI_SEMI: Font = Font { family: Family::Name("IBM Plex Sans"), weight: Weight::Semibold, ..Font::DEFAULT };
pub const UI_BOLD: Font = Font { family: Family::Name("IBM Plex Sans"), weight: Weight::Bold, ..Font::DEFAULT };
/// Цифры, которые меняются (время, значения, кадры): моноширинные, чтобы не прыгали.
pub const NUM: Font = Font::with_name("IBM Plex Mono");
pub const FONTS: [&[u8]; 4] = [
    include_bytes!("../../../assets/fonts/ui/IBMPlexSans-Regular.ttf"),
    include_bytes!("../../../assets/fonts/ui/IBMPlexSans-SemiBold.ttf"),
    include_bytes!("../../../assets/fonts/ui/IBMPlexSans-Bold.ttf"),
    include_bytes!("../../../assets/fonts/ui/IBMPlexMono-Regular.ttf"),
];

// ---------- поверхности ----------

/// Единственная тень: у того, что лежит поверх (окно, панель, список).
pub fn shadow() -> Shadow {
    Shadow { color: p().shadow, offset: Vector::new(0.0, 8.0), blur_radius: 24.0 }
}

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}

pub fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

fn line(color: Color) -> Border {
    Border { color, width: 1.0, radius: border::Radius::default() }
}

/// Без рамки: ширина 0 (прозрачная рамка шириной 1 съела бы тонкие заливки, например дорожку ползунка).
fn no_border() -> Border {
    Border::default()
}

pub fn theme() -> Theme {
    let c = p();
    Theme::custom(if is_dark() { "LoopViz тёмная" } else { "LoopViz" }, Palette { background: c.paper, text: c.ink, primary: c.ink, success: c.ink, warning: c.accent, danger: c.danger })
}

// ---------- числа ----------

/// Число с десятичной запятой: 12,31.
pub fn num_fmt(v: f32, digits: usize) -> String {
    format!("{v:.digits$}").replace('.', ",")
}

/// Значение с единицей через неразрывный пробел: «12,31 с».
pub fn unit(value: impl std::fmt::Display, unit: &str) -> String {
    format!("{value}\u{00A0}{unit}")
}

// ---------- текст ----------

/// Основной текст и значения: 13/20.
pub fn label<'a>(s: impl text::IntoFragment<'a>) -> Text<'a> {
    text(s).size(T_BODY).line_height(lh(20.0))
}

/// Подпись поля и служебное: 11/16, серый.
pub fn caption<'a>(s: impl text::IntoFragment<'a>) -> Text<'a> {
    text(s).size(T_LABEL).line_height(lh(16.0)).color(p().muted)
}

/// Выделенный текст: 13/20 полужирный.
pub fn strong<'a>(s: impl text::IntoFragment<'a>) -> Text<'a> {
    label(s).font(UI_SEMI)
}

/// Заголовок: 16/24 жирный.
pub fn title<'a>(s: impl text::IntoFragment<'a>) -> Text<'a> {
    text(s).size(T_TITLE).line_height(lh(24.0)).font(UI_BOLD)
}

/// Значение-число: 13/20 моноширинный.
pub fn num<'a>(s: impl text::IntoFragment<'a>) -> Text<'a> {
    label(s).font(NUM)
}

/// Крупные цифры (время): 24/32 моноширинный.
pub fn display<'a>(s: impl text::IntoFragment<'a>) -> Text<'a> {
    text(s).size(T_DISPLAY).line_height(lh(32.0)).font(NUM)
}

/// Подпись поля из схемы мода: «ГЛУБИНА НЕБА» → «Глубина неба». Латиница (MIDI, BPM) остаётся как есть.
pub fn sentence(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for (i, word) in s.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let latin = word.chars().any(|c| c.is_ascii_alphabetic()) && !word.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c));
        out.push_str(&if latin { word.to_string() } else { word.to_lowercase() });
    }
    let mut chars = out.chars();
    match chars.next() {
        Some(f) => f.to_uppercase().chain(chars).collect(),
        None => out,
    }
}

/// Обрезка в одну строку с многоточием посередине: начало и расширение файла остаются видны.
pub fn ellipsize(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max || max < 5 {
        return s.to_string();
    }
    let tail = (max - 1) / 3;
    let head = max - 1 - tail;
    let start: String = s.chars().take(head).collect();
    let end: String = s.chars().skip(n - tail).collect();
    format!("{start}…{end}")
}

/// Обрезка в конце: для имён модулей и пунктов списков.
pub fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max.saturating_sub(1)).collect::<String>())
    }
}

/// Сообщение об ошибке: полоса слева, слово «Ошибка», красный текст. Отличается формой, а не только цветом.
pub fn error<'a>(s: impl Into<String>) -> Element<'a, Message> {
    flagged(p().danger, format!("Ошибка: {}", s.into()))
}

/// Предупреждение без ошибки (зона скрыта и т. п.): серая полоса.
pub fn warn<'a>(s: impl Into<String>) -> Element<'a, Message> {
    flagged(p().faint, s.into())
}

fn flagged<'a>(c: Color, s: String) -> Element<'a, Message> {
    let color = if c == p().danger { p().danger } else { p().ink };
    row![container(Space::new()).width(2).height(Length::Fill).style(move |_| container::Style::default().background(c)), text(s).size(T_LABEL).line_height(lh(16.0)).color(color)]
        .spacing(S2)
        .height(Length::Shrink)
        .into()
}

// ---------- кнопки ----------

fn btn_text<'a>(s: impl text::IntoFragment<'a>) -> Text<'a> {
    text(s).size(12.0).line_height(lh(16.0)).font(UI_SEMI)
}

fn plain(_: &Theme, status: button::Status) -> button::Style {
    let (bg, fg) = match status {
        button::Status::Hovered => (p().hover, p().ink),
        button::Status::Pressed => (p().line, p().ink),
        button::Status::Disabled => (Color::TRANSPARENT, p().faint),
        button::Status::Active => (Color::TRANSPARENT, p().ink),
    };
    button::Style { background: Some(bg.into()), text_color: fg, border: no_border(), shadow: Shadow::default(), snap: true }
}

/// Текстовое действие: ЗАГЛАВНЫЕ 12 полужирные, высота 24, подложка при наведении.
pub fn action<'a>(s: impl text::IntoFragment<'a>) -> Button<'a, Message> {
    button(container(btn_text(s)).center_y(Length::Fill)).height(H_SM).padding([0.0, S2]).style(plain)
}

/// То же в верхней полосе: высота 32.
pub fn action_lg<'a>(s: impl text::IntoFragment<'a>) -> Button<'a, Message> {
    button(container(btn_text(s)).center_y(Length::Fill)).height(H_LG).padding([0.0, S3]).style(plain)
}

/// Действие со значком: значок 16 + слово.
pub fn icon_action<'a>(i: Icon, s: impl text::IntoFragment<'a>, hanging: bool) -> Button<'a, Message> {
    let left = if hanging { 0.0 } else { S2 };
    button(row![svg_icon(i, 16.0, p().ink), btn_text(s)].spacing(S1).align_y(Alignment::Center).height(Length::Fill))
        .height(H_SM)
        .padding(Padding { top: 0.0, bottom: 0.0, left, right: S2 })
        .style(plain)
}

/// Квадратная кнопка-значок: 24 или 32.
pub fn icon_btn<'a>(i: Icon, enabled: bool, size: f32) -> Button<'a, Message> {
    button(container(svg_icon(i, 16.0, if enabled { p().ink } else { p().faint })).center(Length::Fill)).width(size).height(size).padding(0).style(plain)
}

/// Подчёркнутая ссылка-действие: второстепенное, но заметно нажимаемое (не путать с серой подписью).
pub fn link<'a>(s: impl Into<String>) -> Button<'a, Message> {
    let s: String = s.into();
    button(rich_text![span::<(), Font>(s).underline(true)].size(T_LABEL).line_height(lh(16.0)).color(p().ink))
        .padding(0)
        .style(|_, status| {
            let fg = match status {
                button::Status::Disabled => p().faint,
                button::Status::Hovered | button::Status::Pressed => p().action,
                button::Status::Active => p().ink,
            };
            button::Style { background: None, text_color: fg, border: no_border(), shadow: Shadow::default(), snap: true }
        })
}

/// Залитая тушью кнопка: главное нейтральное действие (пуск, сохранить в окне вопроса).
pub fn solid<'a>(s: impl text::IntoFragment<'a>, h: f32) -> Button<'a, Message> {
    button(container(btn_text(s)).center_y(Length::Fill)).height(h).padding([0.0, if h > H_SM { S4 } else { S3 }]).style(|_, status| {
        let (bg, fg) = match status {
            button::Status::Hovered => (p().ink_hover, p().paper),
            button::Status::Pressed => (p().ink_press, p().paper),
            button::Status::Disabled => (p().line, p().muted),
            button::Status::Active => (p().ink, p().paper),
        };
        button::Style { background: Some(bg.into()), text_color: fg, border: no_border(), shadow: Shadow::default(), snap: true }
    })
}

/// Кнопка-обводка: пара к залитой той же высоты.
pub fn outline<'a>(s: impl text::IntoFragment<'a>, h: f32) -> Button<'a, Message> {
    button(container(btn_text(s)).center_y(Length::Fill)).height(h).padding([0.0, if h > H_SM { S4 } else { S3 }]).style(|_, status| {
        let (bg, border) = match status {
            button::Status::Hovered => (p().hover, p().ink),
            button::Status::Pressed => (p().line, p().ink),
            button::Status::Disabled => (Color::TRANSPARENT, p().line),
            button::Status::Active => (Color::TRANSPARENT, p().ink),
        };
        let fg = if status == button::Status::Disabled { p().faint } else { p().ink };
        button::Style { background: Some(bg.into()), text_color: fg, border: line(border), shadow: Shadow::default(), snap: true }
    })
}

/// Главное действие окна: одно на экран (экспорт).
pub fn primary<'a>(s: impl text::IntoFragment<'a>, h: f32) -> Button<'a, Message> {
    button(container(text(s).size(12.0).line_height(lh(16.0)).font(UI_BOLD)).center_y(Length::Fill)).height(h).padding([0.0, S4]).style(|_, status| {
        let bg = match status {
            button::Status::Hovered => p().action_deep,
            button::Status::Pressed => p().action_press,
            button::Status::Disabled => p().line,
            button::Status::Active => p().action,
        };
        let fg = if status == button::Status::Disabled { p().muted } else { p().on_action };
        button::Style { background: Some(bg.into()), text_color: fg, border: no_border(), shadow: Shadow::default(), snap: true }
    })
}

/// Сегмент переключателя: высота 24; выбранный залит тушью; `alert` — в слое ошибка.
pub fn tab<'a>(s: impl text::IntoFragment<'a>, selected: bool) -> Button<'a, Message> {
    tab_alert(s, selected, false)
}

/// Ширину сегмента задаёт вызывающий: сегменты одного переключателя равны.
pub fn tab_alert<'a>(s: impl text::IntoFragment<'a>, selected: bool, alert: bool) -> Button<'a, Message> {
    button(container(text(s).size(T_LABEL).line_height(lh(16.0)).font(UI_SEMI)).center(Length::Fill)).height(H_SM).padding([0.0, S1]).style(move |_, status| {
        let hot = if alert { p().danger } else { p().ink };
        if selected {
            return button::Style { background: Some(hot.into()), text_color: p().paper, border: line(hot), shadow: Shadow::default(), snap: true };
        }
        let (bg, border) = match status {
            button::Status::Hovered => (p().hover, hot),
            button::Status::Pressed => (p().line, hot),
            _ => (Color::TRANSPARENT, if alert { p().danger } else { p().line }),
        };
        let fg = if alert { p().danger } else if status == button::Status::Disabled { p().faint } else { p().ink };
        button::Style { background: Some(bg.into()), text_color: fg, border: line(border), shadow: Shadow::default(), snap: true }
    })
}

/// Карточка модуля в сетке: выбранная обведена тушью 2 px, наведение — серой рамкой 2 px.
pub fn card<'a>(content: impl Into<Element<'a, Message>>, selected: bool) -> Button<'a, Message> {
    button(content).padding(S1).width(Length::Fill).style(move |_, status| {
        let border = match (selected, status) {
            (true, _) => Border { color: p().ink, width: 2.0, radius: border::Radius::default() },
            (false, button::Status::Hovered | button::Status::Pressed) => Border { color: p().faint, width: 2.0, radius: border::Radius::default() },
            _ => line(p().line),
        };
        let bg = if status == button::Status::Pressed { p().hover } else { p().paper };
        button::Style { background: Some(bg.into()), text_color: p().ink, border, shadow: Shadow::default(), snap: true }
    })
}

/// Заголовок раздела: номер моноширинным, название 16 жирным, стрелка сворачивания.
pub fn section_head<'a>(number: &'a str, name: &'a str, open: bool) -> Button<'a, Message> {
    button(
        row![
            text(number).size(T_LABEL).line_height(lh(24.0)).font(NUM).color(p().muted),
            title(name),
            Space::new().width(Length::Fill),
            svg_icon(if open { Icon::ChevronUp } else { Icon::ChevronDown }, 16.0, p().muted),
        ]
        .spacing(S2)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([S4, 0.0])
    .style(|_, status| {
        let text_color = if matches!(status, button::Status::Hovered | button::Status::Pressed) { p().action } else { p().ink };
        button::Style { background: None, text_color, border: no_border(), shadow: Shadow::default(), snap: true }
    })
}

// ---------- поля: без рамки, с линейкой снизу; фокус — заливка ----------

fn field_style(invalid: bool) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_, status| {
        let bg = match status {
            text_input::Status::Focused { .. } => p().hover,
            text_input::Status::Hovered => alpha(p().hover, 0.55),
            _ => Color::TRANSPARENT,
        };
        text_input::Style {
            background: Background::Color(bg),
            border: if invalid { Border { color: p().danger, width: 0.0, radius: border::Radius::default() } } else { no_border() },
            icon: p().muted,
            placeholder: p().faint,
            value: p().ink,
            selection: alpha(p().accent, 0.3),
        }
    }
}

fn input_base<'a>(placeholder: &str, value: &str, invalid: bool) -> TextInput<'a, Message> {
    // Без левого поля: значение стоит на той же направляющей, что и подпись над ним.
    text_input(placeholder, value).size(T_BODY).line_height(lh(20.0)).padding(Padding { top: 2.0, bottom: 1.0, left: 0.0, right: S1 }).style(field_style(invalid))
}

pub fn input<'a>(placeholder: &str, value: &str) -> TextInput<'a, Message> {
    input_base(placeholder, value, false)
}

pub fn checked_input<'a>(placeholder: &str, value: &str, invalid: bool) -> TextInput<'a, Message> {
    input_base(placeholder, value, invalid)
}

/// Линейка под полем или списком: 1 px; при ошибке — 2 px красная.
pub fn under<'a>(control: impl Into<Element<'a, Message>>, invalid: bool) -> Element<'a, Message> {
    let (c, h) = if invalid { (p().danger, 2.0) } else { (p().faint, 1.0) };
    column![control.into(), container(Space::new()).width(Length::Fill).height(h).style(move |_| container::Style::default().background(c))].into()
}

/// Поле имени проекта в верхней полосе: 13 полужирный, без линейки, заливка при наведении и фокусе.
pub fn bare_input<'a>(placeholder: &str, value: &str) -> TextInput<'a, Message> {
    text_input(placeholder, value).size(T_BODY).line_height(lh(20.0)).font(UI_SEMI).padding(Padding { top: 0.0, bottom: 0.0, left: 0.0, right: S1 }).style(field_style(false))
}

pub fn pick<'a, T, L, V>(options: L, selected: Option<V>, on: impl Fn(T) -> Message + 'a) -> PickList<'a, T, L, V, Message>
where
    T: ToString + PartialEq + Clone + 'a,
    L: std::borrow::Borrow<[T]> + 'a,
    V: std::borrow::Borrow<T> + 'a,
{
    pick_list(options, selected, on)
        .text_size(T_BODY)
        .text_line_height(lh(20.0))
        .padding(Padding { top: 2.0, bottom: 1.0, left: 0.0, right: 0.0 })
        .width(Length::Fill)
        .style(|_, status| {
            let bg = match status {
                pick_list::Status::Opened { .. } => p().hover,
                pick_list::Status::Hovered => alpha(p().hover, 0.55),
                pick_list::Status::Active => Color::TRANSPARENT,
            };
            pick_list::Style { text_color: p().ink, placeholder_color: p().faint, handle_color: p().ink, background: bg.into(), border: no_border() }
        })
        .menu_style(|_| menu::Style { background: p().paper.into(), border: line(p().ink), text_color: p().ink, selected_text_color: p().paper, selected_background: p().ink.into(), shadow: shadow() })
}

pub fn check<'a>(name: impl text::IntoFragment<'a>, value: bool) -> Checkbox<'a, Message> {
    checkbox(value).label(name).text_size(T_BODY).text_line_height(lh(20.0)).size(12).spacing(S2).style(|_, status| {
        let (checked, hovered, disabled) = match status {
            checkbox::Status::Active { is_checked } => (is_checked, false, false),
            checkbox::Status::Hovered { is_checked } => (is_checked, true, false),
            checkbox::Status::Disabled { is_checked } => (is_checked, false, true),
        };
        let edge = if disabled { p().faint } else { p().ink };
        let fill = match (checked, hovered) {
            (true, _) => edge,
            (false, true) => p().hover,
            (false, false) => Color::TRANSPARENT,
        };
        checkbox::Style { background: fill.into(), icon_color: p().paper, border: line(edge), text_color: Some(if disabled { p().faint } else { p().ink }) }
    })
}

/// Ползунок: линия 2 px, слева тушь, справа серая; ручка — кольцо, при наведении крупнее (без цвета акцента).
pub fn slide<'a>(range: std::ops::RangeInclusive<f32>, value: f32, on: impl Fn(f32) -> Message + 'a) -> Slider<'a, f32, Message> {
    slider(range, value, on).height(16).style(|_, status| {
        let radius = match status {
            slider::Status::Active => 6.0,
            _ => 7.0,
        };
        slider::Style {
            rail: slider::Rail { backgrounds: (p().ink.into(), p().faint.into()), width: 2.0, border: no_border() },
            handle: slider::Handle { shape: slider::HandleShape::Circle { radius }, background: p().ink.into(), border_width: 2.0, border_color: p().paper },
        }
    })
}

pub fn progress<'a>(value: f32) -> iced::widget::ProgressBar<'a> {
    progress_bar(0.0..=1.0, value).girth(4).style(|_| progress_bar::Style { background: p().line.into(), bar: p().action.into(), border: no_border() })
}

pub fn hline<'a>() -> rule::Rule<'a> {
    rule::horizontal(1).style(|_| rule::Style { color: p().line, radius: border::Radius::default(), fill_mode: rule::FillMode::Full, snap: true })
}

/// Вертикальная линейка колонки: продолжает края панелей через верхнюю полосу и транспорт.
pub fn vline<'a>() -> Container<'a, Message> {
    container(Space::new()).width(1).height(Length::Fill).style(|_| container::Style::default().background(p().line))
}

// ---------- контейнеры ----------

/// Вертикальная прокрутка с тонкой полосой (без скруглений).
pub fn scroll<'a>(content: impl Into<Element<'a, Message>>) -> Scrollable<'a, Message> {
    scrollable(content)
        .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(4).scroller_width(4).margin(2)))
        .height(Length::Fill)
        .style(|_, status| {
            let active = matches!(status, scrollable::Status::Hovered { is_vertical_scrollbar_hovered: true, .. } | scrollable::Status::Dragged { .. });
            let rail = scrollable::Rail { background: None, border: no_border(), scroller: scrollable::Scroller { background: (if active { p().muted } else { p().line }).into(), border: no_border() } };
            scrollable::Style {
                container: container::Style::default(),
                vertical_rail: rail,
                horizontal_rail: rail,
                gap: None,
                auto_scroll: scrollable::AutoScroll { background: p().paper.into(), border: line(p().line), shadow: Shadow::default(), icon: p().ink },
            }
        })
}

pub fn surface<'a>(content: impl Into<Element<'a, Message>>) -> Container<'a, Message> {
    container(content).style(|_| container::Style::default().background(p().paper))
}

/// Сцена с превью.
pub fn stage<'a>(content: impl Into<Element<'a, Message>>) -> Container<'a, Message> {
    container(content).center(Length::Fill).style(|_| container::Style::default().background(p().stage))
}

/// Лист превью: рамка 1 px, без тени — он часть сцены, а не слой поверх.
pub fn sheet<'a>(content: impl Into<Element<'a, Message>>) -> Container<'a, Message> {
    container(content).padding(1).style(|_| container::Style { border: line(p().line), background: Some(p().paper.into()), ..container::Style::default() })
}

pub fn chip<'a>(color: Color) -> Container<'a, Message> {
    container(Space::new()).height(S4).width(Length::Fill).style(move |_| container::Style { background: Some(color.into()), border: line(alpha(p().ink, 0.15)), ..container::Style::default() })
}

pub fn dot<'a>(color: Color) -> Container<'a, Message> {
    container(Space::new()).width(8).height(8).style(move |_| container::Style::default().background(color))
}

/// Подсказка при наведении: тёмная плашка 11/16.
pub fn hint<'a>(content: impl Into<Element<'a, Message>>, tip: &'a str) -> Element<'a, Message> {
    iced::widget::tooltip(
        content,
        container(text(tip).size(T_LABEL).line_height(lh(16.0)).color(p().paper)).padding([S1, S2]).max_width(280).style(|_| container::Style::default().background(p().ink)),
        iced::widget::tooltip::Position::Bottom,
    )
    .gap(S1)
    .into()
}

/// Подпись с подсказкой: подчёркнута, значка «?» нет.
pub fn caption_hint<'a>(name: String, tip: &'a str) -> Element<'a, Message> {
    hint(rich_text![span::<(), Font>(name).underline(true)].size(T_LABEL).line_height(lh(16.0)).color(p().muted), tip)
}

/// То, что лежит поверх: окно вопроса, панель экспорта, пустое состояние. Одна тень на всё.
pub fn floating<'a>(content: impl Into<Element<'a, Message>>, raised: bool) -> Container<'a, Message> {
    container(content).padding(S6).style(move |_| container::Style {
        background: Some(p().paper.into()),
        border: line(if raised { p().ink } else { p().line }),
        shadow: if raised { shadow() } else { Shadow::default() },
        text_color: Some(p().ink),
        ..container::Style::default()
    })
}

/// Затемнение под окном вопроса.
pub fn scrim<'a>(content: impl Into<Element<'a, Message>>) -> Container<'a, Message> {
    container(content).center(Length::Fill).style(|_| container::Style::default().background(p().scrim))
}
