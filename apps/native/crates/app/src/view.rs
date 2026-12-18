//! Вид приложения на одной сетке из трёх колонок: боковая (320) | сцена (гибкая) | боковая (320).
//! Колонки сквозные: верхняя полоса, тело и транспорт делятся одними краями, на краях — линейки.
//! Все размеры, кегли и цвета — токены из `style.rs`; проверка — Ctrl+Shift+G.

use iced::widget::{button, canvas, column, container, image, mouse_area, opaque, row, shader, stack, text, Column, Space};
use iced::{Alignment, Color, Element, Length, Padding};
use loopviz_core::layout::{Slot, LAYOUT_PRESETS};
use loopviz_core::project::Resolution;
use loopviz_core::theme::{linear_to_srgb, ThemeSettings, THEME_PRESETS};
use loopviz_core::timeline::Duration as DurationMode;
use loopviz_mods::fonts::FAMILY_NAMES;
use serde_json::Value;

use crate::app::{App, Choice, Message, Modal, NumField, Pending, Recent, ToastKind, BOTTOM, STAGE_CAPTION, TOP};
use crate::catalog::CatalogEntry;
use crate::grid::{GridOverlay, Guide};
use crate::icons::{icon, Icon};
use crate::overlay::ZoneOverlay;
use crate::preview::Preview;
use crate::style::{self as ui, H_LG, H_SM, S1, S2, S3, S4, S6};
use crate::thumbs;
use crate::waveform::Waveform;

/// Разделы левой панели с номерами (по названиям работает LOOPVIZ_COLLAPSED).
pub const SECTIONS: [&str; 5] = ["Источник", "Раскладка", "Тема", "Постобработка", "Моды"];
const NUMBERS: [&str; 5] = ["01", "02", "03", "04", "05"];

/// Тона акцента для быстрого выбора: (тон OKLCH, насыщенность).
const ACCENT_SWATCHES: [(f32, f32); 8] = [(30.0, 0.19), (55.0, 0.17), (85.0, 0.16), (140.0, 0.15), (190.0, 0.12), (245.0, 0.15), (290.0, 0.16), (345.0, 0.17)];

/// Средняя ширина знака Plex Sans 13 px: для обрезки имён в одну строку.
const CHAR_W: f32 = 6.4;

fn pct(v: f32) -> String {
    format!("{:.0}\u{202F}%", v * 100.0)
}

/// Строка «подпись … значение» над ползунком; низы выровнены (подпись 11/16, значение 13/20).
fn value_row<'a>(name: Element<'a, Message>, shown: String) -> Element<'a, Message> {
    row![name, Space::new().width(Length::Fill), ui::num(shown)].align_y(Alignment::End).into()
}

fn slider_fmt<'a>(name: Element<'a, Message>, value: f32, shown: String, range: std::ops::RangeInclusive<f32>, step: f32, on: impl Fn(f32) -> Message + 'a) -> Element<'a, Message> {
    column![value_row(name, shown), ui::slide(range, value, on).step(step)].spacing(S1).into()
}

fn slider_row<'a>(name: &str, value: f32, range: std::ops::RangeInclusive<f32>, step: f32, on: impl Fn(f32) -> Message + 'a) -> Element<'a, Message> {
    let digits = if step >= 1.0 { 0 } else if step >= 0.1 { 1 } else { 2 };
    slider_fmt(ui::caption(ui::sentence(name)).into(), value, ui::num_fmt(value, digits), range, step, on)
}

fn slider_pct<'a>(name: &str, tip: Option<&'a str>, value: f32, range: std::ops::RangeInclusive<f32>, on: impl Fn(f32) -> Message + 'a) -> Element<'a, Message> {
    let label = match tip {
        Some(t) => ui::caption_hint(name.to_string(), t),
        None => ui::caption(name.to_string()).into(),
    };
    slider_fmt(label, value, pct(value), range, 0.01, on)
}

/// Поле: подпись сверху, 4 px до контрола.
fn field<'a>(name: impl Into<Element<'a, Message>>, control: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    column![name.into(), control.into()].spacing(S1).width(Length::Fill).into()
}

/// Строка файла источника: подпись 48 px и значение.
fn file_row<'a>(kind: &'static str, value: Element<'a, Message>) -> Element<'a, Message> {
    row![container(ui::caption(kind)).width(48), value].align_y(Alignment::Center).height(H_SM).into()
}

fn srgb(c: [f32; 3]) -> Color {
    Color::from_rgb(linear_to_srgb(c[0]), linear_to_srgb(c[1]), linear_to_srgb(c[2]))
}

#[derive(Clone, PartialEq)]
struct ResOpt(Resolution);

impl std::fmt::Display for ResOpt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            Resolution::Hd => "1080p · 1080 × 1920",
            Resolution::Uhd => "4K · 2160 × 3840",
        })
    }
}

#[derive(Clone, PartialEq)]
struct FpsOpt(u32);

impl std::fmt::Display for FpsOpt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}\u{00A0}кадров/с", self.0)
    }
}

#[derive(Clone, PartialEq)]
struct CodecOpt(String);

impl std::fmt::Display for CodecOpt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0 == "hevc" { "HEVC · файл меньше, открывается не везде" } else { "H.264 · открывается везде" })
    }
}

fn short_codec(c: &str) -> &'static str {
    if c == "hevc" { "HEVC" } else { "H.264" }
}

fn short_res(r: Resolution) -> &'static str {
    match r {
        Resolution::Hd => "1080p",
        Resolution::Uhd => "4K",
    }
}

fn plural(n: u32, one: &str, few: &str, many: &str) -> String {
    let (m10, m100) = (n % 10, n % 100);
    let w = if m10 == 1 && m100 != 11 {
        one
    } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
        few
    } else {
        many
    };
    format!("{n}\u{00A0}{w}")
}

/// Кнопка-меню: текст и стрелка, высота 32.
fn menu_button<'a>(label: String, open: bool) -> button::Button<'a, Message> {
    button(row![text(label).size(12.0).font(ui::UI_SEMI), icon(if open { Icon::ChevronUp } else { Icon::ChevronDown }, 16.0, ui::p().ink)].spacing(S1).align_y(Alignment::Center).height(Length::Fill))
        .height(H_LG)
        .padding([0.0, S3])
        .style(|_, status| {
            let bg = match status {
                button::Status::Hovered => ui::p().hover,
                button::Status::Pressed => ui::p().line,
                _ => Color::TRANSPARENT,
            };
            button::Style { background: Some(bg.into()), text_color: ui::p().ink, ..Default::default() }
        })
}

impl App {
    /// Вид окна; LOOPVIZ_EXPLAIN=1 обводит границы раскладки каждого виджета (встроенный `explain` iced), Ctrl+Shift+G — сетка.
    pub fn view(&self) -> Element<'_, Message> {
        let mut root = self.view_root();
        if std::env::var_os("LOOPVIZ_EXPLAIN").is_some() {
            root = root.explain(Color { a: 0.55, ..Color::from_rgb8(0xe0, 0x00, 0x7a) });
        }
        if self.grid {
            root = stack![root, canvas(self.grid_overlay()).width(Length::Fill).height(Length::Fill)].into();
        }
        root
    }

    /// Направляющие для слоя проверки вёрстки.
    fn grid_overlay(&self) -> GridOverlay {
        let (w, h) = (self.window.width, self.window.height);
        let col = self.col();
        let g = |x: f32, edge: bool| Guide { x, label: format!("{x:.0}"), edge };
        let (pw, ph) = self.preview_size();
        let (lw, lh) = (pw as f32 / self.scale, ph as f32 / self.scale);
        let note = format!("превью {} · сетка 8 px · Ctrl+Shift+G", self.fps.text);
        if self.focus_mode {
            let top = (h - (lh + 2.0 + 4.0 + STAGE_CAPTION)) / 2.0;
            return GridOverlay { guides: vec![], rows: vec![], preview: Some(iced::Rectangle { x: (w - lw) / 2.0, y: top, width: lw, height: lh }), note };
        }
        let guides = vec![g(S4, false), g(col - S4, false), g(col, true), g(w - col, true), g(w - col + S4, false), g(w - S4, false)];
        let stage_h = h - TOP - BOTTOM;
        let top = TOP + (stage_h - (lh + 2.0 + 4.0 + STAGE_CAPTION)) / 2.0;
        let x = col + (w - 2.0 * col - lw) / 2.0;
        GridOverlay {
            guides,
            rows: vec![(TOP, format!("верх {TOP:.0}")), (h - BOTTOM, format!("транспорт {:.0}", h - BOTTOM))],
            preview: Some(iced::Rectangle { x, y: top + 1.0, width: lw, height: lh }),
            note,
        }
    }

    fn view_root(&self) -> Element<'_, Message> {
        let col = self.col();
        let main: Element<'_, Message> = if self.focus_mode {
            self.center()
        } else {
            column![
                self.top_bar(),
                container(row![ui::surface(self.left_panel()).width(col - 1.0), ui::vline(), self.center(), ui::vline(), ui::surface(self.right_panel()).width(col - 1.0)]).height(Length::Fill),
                self.transport(),
            ]
            .into()
        };
        if !(self.export_panel && !self.export.running) && self.modal.is_none() && !self.drag_hover {
            return main;
        }
        let mut layers = stack![main];
        if self.export_panel && !self.export.running {
            layers = layers.push(mouse_area(Space::new().width(Length::Fill).height(Length::Fill)).on_press(Message::ToggleExportPanel));
            layers = layers.push(container(opaque(self.export_panel_view())).width(Length::Fill).align_x(Alignment::End).padding(Padding { top: TOP, right: 0.0, bottom: 0.0, left: 0.0 }));
        }
        if let Some(m) = &self.modal {
            layers = layers.push(opaque(ui::scrim(self.modal_view(m))));
        }
        if self.drag_hover {
            layers = layers.push(
                container(column![ui::title("Отпустите файлы"), ui::caption("Аудио (WAV, MP3, FLAC, OGG, AIFF), MIDI или проект .loopviz")].spacing(S2).align_x(Alignment::Center))
                    .center(Length::Fill)
                    .style(|_| iced::widget::container::Style {
                        background: Some(Color { a: 0.9, ..ui::p().paper }.into()),
                        border: iced::Border { color: ui::p().ink, width: 2.0, radius: 0.0.into() },
                        ..Default::default()
                    }),
            );
        }
        layers.into()
    }

    // ---------- верхняя полоса: проект | файл и история | экспорт ----------

    fn top_bar(&self) -> Element<'_, Message> {
        let col = self.col();
        let status: Element<'_, Message> = if self.dirty {
            text("не сохранено").size(ui::T_LABEL).line_height(iced::widget::text::LineHeight::Absolute(16.0.into())).color(ui::p().action).into()
        } else if let Some(p) = &self.path {
            ui::caption(ui::ellipsize(&p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), 30)).into()
        } else {
            ui::caption("новый проект").into()
        };
        let project = row![
            row![ui::dot(ui::p().ink), text("LOOPVIZ").size(ui::T_BODY).font(ui::UI_BOLD)].spacing(S2).align_y(Alignment::Center),
            column![ui::hint(ui::bare_input("Название проекта", &self.project.name).on_input(Message::Rename), "Имя проекта; из него же имя файла ролика"), status],
        ]
        .spacing(S4)
        .align_y(Alignment::Center);
        let recent: Element<'_, Message> = if self.recent.is_empty() {
            container(ui::caption("Недавних нет")).center_y(H_LG).into()
        } else {
            let items: Vec<Recent> = self.recent.iter().map(|p| Recent { path: p.clone() }).collect();
            container(ui::under(ui::pick(items, None::<Recent>, Message::OpenRecent).placeholder("Недавние").padding(Padding { top: 6.0, bottom: 5.0, left: S1, right: S1 }), false)).width(168).into()
        };
        let files = row![
            ui::hint(ui::action_lg("НОВЫЙ").on_press(Message::NewProject), "Новый проект · Ctrl+N"),
            ui::hint(ui::action_lg("ОТКРЫТЬ").on_press(Message::OpenProject), "Открыть проект · Ctrl+O"),
            ui::hint(ui::action_lg("СОХРАНИТЬ").on_press(Message::SaveProject), "Сохранить · Ctrl+S"),
            ui::hint(ui::action_lg("СОХРАНИТЬ КАК").on_press(Message::SaveAs), "Сохранить в другой файл · Ctrl+Shift+S"),
            Space::new().width(S2),
            recent,
            Space::new().width(Length::Fill),
            ui::hint(ui::icon_btn(self.theme_icon(), true, H_LG).on_press(Message::CycleTheme), self.theme_tip()),
            Space::new().width(S2),
            ui::hint(ui::icon_btn(Icon::Undo, self.can_undo(), H_LG).on_press_maybe(self.can_undo().then_some(Message::Undo)), "Отменить · Ctrl+Z"),
            ui::hint(ui::icon_btn(Icon::Redo, self.can_redo(), H_LG).on_press_maybe(self.can_redo().then_some(Message::Redo)), "Повторить · Ctrl+Shift+Z"),
        ]
        .align_y(Alignment::Center);
        let bar = row![
            container(project).width(col - 1.0).height(Length::Fill).padding([0.0, S4]).center_y(Length::Fill),
            ui::vline(),
            container(files).width(Length::Fill).height(Length::Fill).padding([0.0, S2]).center_y(Length::Fill),
            ui::vline(),
            container(self.export_cluster()).width(col - 1.0).height(Length::Fill).padding([0.0, S4]).align_x(Alignment::End).center_y(Length::Fill),
        ];
        column![ui::surface(bar).height(TOP - 1.0), ui::hline()].into()
    }

    fn theme_icon(&self) -> Icon {
        match self.theme_pref {
            crate::app::ThemePref::System => Icon::Auto,
            crate::app::ThemePref::Light => Icon::Sun,
            crate::app::ThemePref::Dark => Icon::Moon,
        }
    }

    fn theme_tip(&self) -> &'static str {
        match (self.theme_pref, self.system_dark) {
            (crate::app::ThemePref::System, true) => "Тема: как в системе (сейчас тёмная). Щелчок — светлая",
            (crate::app::ThemePref::System, false) => "Тема: как в системе (сейчас светлая). Щелчок — светлая",
            (crate::app::ThemePref::Light, _) => "Тема: светлая. Щелчок — тёмная",
            (crate::app::ThemePref::Dark, _) => "Тема: тёмная. Щелчок — как в системе",
        }
    }

    fn export_cluster(&self) -> Element<'_, Message> {
        if self.export.running {
            let status = if self.export.preparing { "кодировщик…".to_string() } else { format!("{}/{}", self.export.frame, self.export.frames) };
            return row![container(ui::progress(self.export.progress)).width(88), ui::num(status), Space::new().width(Length::Fill), ui::link("Отменить").on_press(Message::CancelExport)]
                .spacing(S3)
                .align_y(Alignment::Center)
                .into();
        }
        let e = &self.project.export;
        let settings = ui::hint(menu_button(format!("{} · {} · {}", short_res(e.resolution), e.fps, short_codec(&e.codec)), self.export_panel).on_press(Message::ToggleExportPanel), "Параметры экспорта");
        let go = ui::primary("ЭКСПОРТ", H_LG).on_press_maybe(self.analysis.as_ref().map(|_| Message::StartExport));
        let go: Element<'_, Message> = if self.analysis.is_some() { ui::hint(go, "Сохранить ролик MP4 · Ctrl+E") } else { ui::hint(go, "Сначала добавьте аудио: по нему считается длина ролика") };
        row![settings, go].spacing(S2).align_y(Alignment::Center).into()
    }

    fn export_panel_view(&self) -> Element<'_, Message> {
        let e = &self.project.export;
        let tl = self.project.timeline();
        let body = column![
            ui::title("Экспорт"),
            field(ui::caption("Размер кадра"), ui::under(ui::pick(vec![ResOpt(Resolution::Hd), ResOpt(Resolution::Uhd)], Some(ResOpt(e.resolution)), |r: ResOpt| Message::ExportResolution(r.0)), false)),
            field(ui::caption("Частота кадров"), ui::under(ui::pick(vec![FpsOpt(30), FpsOpt(60)], Some(FpsOpt(e.fps)), |f: FpsOpt| Message::ExportFps(f.0)), false)),
            field(ui::caption("Кодек"), ui::under(ui::pick(vec![CodecOpt("h264".into()), CodecOpt("hevc".into())], Some(CodecOpt(e.codec.clone())), |c: CodecOpt| Message::ExportCodec(c.0)), false)),
            column![
                value_row(ui::caption("Длина ролика").into(), ui::unit(ui::num_fmt(tl.total_duration(), 2), "с")),
                value_row(ui::caption("Примерный размер").into(), format!("около {}", ui::unit(format!("{:.0}", self.export_size_estimate().max(1.0)), "МБ"))),
            ]
            .spacing(S1),
            ui::caption("Кодирует видеокарта, если умеет; иначе процессор, это медленнее."),
            ui::primary("ЭКСПОРТ MP4", H_LG).width(Length::Fill).on_press_maybe(self.analysis.as_ref().map(|_| Message::StartExport)),
        ]
        .spacing(S4)
        .width(self.col() - 1.0 - 2.0 * S6);
        ui::floating(body, true).into()
    }

    fn toast_view<'a>(&'a self, t: &'a crate::app::Toast) -> Element<'a, Message> {
        let edge = match t.kind {
            ToastKind::Error => ui::p().danger,
            ToastKind::Success => ui::p().success,
            ToastKind::Info => ui::p().ink,
        };
        let msg: Element<'a, Message> = if t.kind == ToastKind::Error { ui::error(t.text.clone()) } else { ui::label(&t.text).into() };
        let mut r = row![container(msg).max_width(440)].spacing(S2).align_y(Alignment::Center);
        for (label, m) in &t.actions {
            r = r.push(ui::action(label.as_str()).on_press(m.clone()));
        }
        r = r.push(ui::icon_btn(Icon::Close, true, H_SM).on_press(Message::DismissToast));
        container(r)
            .padding(Padding { top: S1, bottom: S1, left: S3, right: S1 })
            .style(move |_| iced::widget::container::Style { background: Some(ui::p().paper.into()), border: iced::Border { color: edge, width: 1.0, radius: 0.0.into() }, ..Default::default() })
            .into()
    }

    fn modal_view(&self, m: &Modal) -> Element<'_, Message> {
        let (title, body, primary, secondary): (String, String, &str, Option<&str>) = match m {
            Modal::Unsaved(next) => (
                format!("Сохранить изменения в «{}»?", self.project.name),
                format!(
                    "{} Без сохранения правки после последнего сохранения пропадут.",
                    match next {
                        Pending::New => "Вы создаёте новый проект.",
                        Pending::Open | Pending::OpenPath(_) => "Вы открываете другой проект.",
                    }
                ),
                "СОХРАНИТЬ",
                Some("НЕ СОХРАНЯТЬ"),
            ),
            Modal::ReplaceMod { id, .. } => (format!("Мод «{id}» уже установлен"), "Заменить его выбранной папкой? Установленная версия будет удалена.".into(), "ЗАМЕНИТЬ", None),
            Modal::RemoveMod { name, .. } => (format!("Удалить мод «{name}»?"), "Папка мода будет удалена с диска. В проектах, где он выбран, слой станет пустым.".into(), "УДАЛИТЬ", None),
        };
        let mut buttons = row![ui::solid(primary, H_LG).on_press(Message::Answer(Choice::Save))].spacing(S2);
        if let Some(s) = secondary {
            buttons = buttons.push(ui::outline(s, H_LG).on_press(Message::Answer(Choice::Discard)));
        }
        buttons = buttons.push(Space::new().width(Length::Fill)).push(ui::action_lg("ОТМЕНА").on_press(Message::Answer(Choice::Cancel)));
        ui::floating(column![ui::title(title), ui::label(body).color(ui::p().muted), Space::new().height(S2), buttons].spacing(S2).width(448), true).into()
    }

    // ---------- сцена ----------

    fn center(&self) -> Element<'_, Message> {
        let (pw, ph) = self.preview_size();
        let (lw, lh) = (pw as f32 / self.scale, ph as f32 / self.scale);
        let errors: Vec<(Slot, String)> = self.scene_errors.iter().map(|(s, e)| (*s, e.clone())).collect();
        let text_layer = self.module_id(Slot::Overlay).as_deref() == Some("builtin.overlay.text");
        let overlay = canvas(ZoneOverlay { layout: self.project.layout.layout.clone(), gap: self.project.layout.gap, text_layer, errors }).width(lw).height(lh);
        let mut layers = stack![shader(Preview { frame: self.frame.clone() }).width(lw).height(lh), overlay].width(lw).height(lh);
        if self.analysis.is_none() && self.audio_loading.is_none() {
            layers = layers.push(container(self.empty_state()).center(Length::Fill).style(|_| iced::widget::container::Style::default().background(Color { a: 0.72, ..ui::p().paper })));
        } else if self.midi_model.is_none() && !self.project.layout.layout.hidden.contains(&Slot::Midi) {
            if let Some(r) = self.project.layout.layout.slot_rects(lw, lh, self.project.layout.gap * lh).into_iter().find(|r| r.slot == Slot::Midi) {
                let card = ui::floating(
                    column![
                        ui::strong("Здесь ноты из MIDI"),
                        ui::caption("Добавьте MIDI той же партии или скройте зону."),
                        row![ui::solid("ДОБАВИТЬ MIDI", H_SM).on_press(Message::OpenMidi), ui::outline("СКРЫТЬ ЗОНУ", H_SM).on_press(Message::ZoneVisible(Slot::Midi, false))].spacing(S2),
                    ]
                    .spacing(S2),
                    false,
                )
                .padding(S4)
                .max_width(lw - S6);
                layers = layers.push(column![Space::new().height(r.rect.y), container(card).width(Length::Fill).height(r.rect.h).center(Length::Fill)]);
            }
        }
        let caption: Element<'_, Message> = if let Some(t) = &self.toast {
            // Уведомление встаёт на место строки под превью: высота строки постоянная, превью не сдвигается.
            self.toast_view(t)
        } else if self.focus_mode {
            row![
                ui::solid(if self.playing() { "ПАУЗА" } else { "ПУСК" }, H_SM).width(80).on_press_maybe(self.player.as_ref().map(|_| Message::PlayPause)),
                ui::num(format!("{} / {}", ui::num_fmt(self.time(), 2), ui::unit(ui::num_fmt(self.project.timeline().fragment_length(), 2), "с"))),
                Space::new().width(Length::Fill),
                ui::icon_action(Icon::Collapse, "ПАНЕЛИ · ESC", false).on_press(Message::ToggleFocus),
            ]
            .spacing(S3)
            .align_y(Alignment::Center)
            .width(lw.max(320.0))
            .into()
        } else {
            row![Space::new().width(Length::Fill), ui::hint(ui::icon_action(Icon::Expand, "КРУПНО", false).on_press(Message::ToggleFocus), "Превью на всё окно · F")].align_y(Alignment::Center).width(lw.max(240.0)).into()
        };
        let content = column![ui::sheet(layers), container(caption).height(STAGE_CAPTION).center_y(STAGE_CAPTION)].spacing(S1).align_x(Alignment::Center);
        ui::stage(content).into()
    }

    fn empty_state(&self) -> Element<'_, Message> {
        ui::floating(
            column![
                ui::title("Добавьте луп"),
                ui::caption("Аудио задаёт звук и длину ролика. MIDI той же партии оживляет зону нот."),
                row![ui::solid("ДОБАВИТЬ АУДИО", H_SM).on_press(Message::OpenAudio), ui::outline("MIDI", H_SM).on_press(Message::OpenMidi)].spacing(S2),
                ui::caption("Или перетащите файлы в окно: WAV, MP3, FLAC, OGG, AIFF, MIDI, .loopviz"),
            ]
            .spacing(S3),
            false,
        )
        .max_width(304)
        .into()
    }

    /// Раздел левой панели: номер и заголовок сворачивают тело; разделы разделены линейкой.
    fn section<'a>(&'a self, idx: usize, body: impl FnOnce() -> Element<'a, Message>) -> Element<'a, Message> {
        let name = SECTIONS[idx];
        let open = !self.collapsed.contains(name);
        let mut c = column![ui::section_head(NUMBERS[idx], name, open).on_press(Message::ToggleSection(name))];
        if open {
            c = c.push(container(body()).padding(Padding { top: 0.0, bottom: S6, left: 0.0, right: 0.0 }));
        }
        column![c, ui::hline()].into()
    }

    // ---------- левая панель ----------

    fn left_panel(&self) -> Element<'_, Message> {
        let col = column![
            self.section(0, || self.source_section()),
            self.section(1, || self.layout_section()),
            self.section(2, || self.theme_section()),
            self.section(3, || self.post_section()),
            self.section(4, || self.mods_section()),
        ]
        .padding(Padding { top: 0.0, bottom: S6, left: S4, right: S4 });
        ui::scroll(col).into()
    }

    /// Числовое поле с черновиком: линейка краснеет, пока значение не проходит проверку.
    fn num_input(&self, f: NumField, placeholder: &str, width: f32) -> Element<'_, Message> {
        let invalid = self.field_invalid(f);
        container(ui::under(ui::checked_input(placeholder, &self.field_text(f), invalid).font(ui::NUM).on_input(move |s| Message::Draft(f, s)).on_submit(Message::DraftDone(f)), invalid)).width(width).into()
    }

    fn source_section(&self) -> Element<'_, Message> {
        let budget = ((self.col() - 2.0 * S4 - 48.0 - 64.0) / CHAR_W) as usize;
        let audio: Element<'_, Message> = match (&self.audio_loading, &self.project.media.audio, &self.analysis) {
            (Some(name), _, _) => ui::caption(format!("Разбираю «{}»…", ui::ellipsize(name, budget))).into(),
            (None, Some(m), Some(a)) => row![ui::hint(ui::label(ui::ellipsize(&m.name, budget)), m.name.as_str()), Space::new().width(Length::Fill), ui::num(ui::unit(ui::num_fmt(a.duration, 2), "с"))].align_y(Alignment::Center).into(),
            (None, Some(m), None) => ui::label(ui::ellipsize(&m.name, budget)).into(),
            _ => ui::caption("не выбрано").into(),
        };
        let midi: Element<'_, Message> = match (&self.project.media.midi, &self.midi_model) {
            (Some(m), Some(model)) => row![ui::label(ui::ellipsize(&m.name, budget)), Space::new().width(Length::Fill), ui::num(plural(model.notes.len() as u32, "нота", "ноты", "нот"))].align_y(Alignment::Center).into(),
            _ => ui::caption("не выбран: зона нот будет пустой").into(),
        };
        let mut c = column![
            row![ui::icon_action(Icon::Plus, "АУДИО", true).on_press(Message::OpenAudio), ui::icon_action(Icon::Plus, "MIDI", false).on_press(Message::OpenMidi)].spacing(S1),
            column![file_row("Аудио", audio), file_row("MIDI", midi)],
        ]
        .spacing(S3);
        if let Some(e) = &self.source_error {
            c = c.push(ui::error(e.clone()));
        }
        if let Some(m) = &self.midi_model {
            if m.tracks.len() > 1 {
                let sel = self.project.source.selected_tracks.clone();
                let mut tracks = column![ui::caption("Дорожки MIDI")].spacing(S1);
                for t in &m.tracks {
                    let on = sel.as_ref().is_none_or(|s| s.contains(&t.index));
                    let idx = t.index;
                    tracks = tracks.push(ui::check(format!("{} · {}", ui::clip(&t.name, 24), plural(t.note_count as u32, "нота", "ноты", "нот")), on).on_toggle(move |v| Message::ToggleTrack(idx, v)));
                }
                c = c.push(tracks);
            }
        }
        let origin = if self.project.source.bpm_from_midi { " · из MIDI" } else if self.bpm_estimated { " · оценка" } else { "" };
        let bpm_label = ui::caption_hint(
            format!("Темп{origin}"),
            "От темпа зависят такты на волне, привязка фрагмента и движение модулей. Оценка по звуку бывает вдвое меньше или больше: поправьте кнопками ×2 и ÷2 или настучите темп кнопкой ТАП.",
        );
        let bpm = field(
            bpm_label,
            row![
                self.num_input(NumField::Bpm, "—", 64.0),
                Space::new().width(S1),
                ui::hint(ui::action("×2").on_press(Message::BpmScale(2.0)), "Удвоить темп"),
                ui::hint(ui::action("÷2").on_press(Message::BpmScale(0.5)), "Уменьшить темп вдвое"),
                ui::hint(ui::action("ТАП").on_press(Message::TapTempo), "Нажимайте в такт музыке: темп считается после трёх нажатий"),
            ]
            .align_y(Alignment::End),
        );
        let beats = container(field(ui::caption("Долей"), self.num_input(NumField::BeatsPerBar, "—", 48.0))).width(48);
        c = c.push(row![bpm, beats].spacing(S4));
        for f in [NumField::Bpm, NumField::BeatsPerBar] {
            if self.field_invalid(f) {
                c = c.push(ui::error(format!("{}. Enter — вернуть прежнее.", f.hint())));
            }
        }
        if self.midi_model.is_some() {
            c = c.push(slider_fmt(
                ui::caption_hint("Сдвиг MIDI".into(), "Если ноты опережают звук или отстают, сдвиньте их здесь"),
                self.project.source.midi_offset_ms,
                ui::unit(format!("{:+.0}", self.project.source.midi_offset_ms), "мс"),
                -500.0..=500.0,
                1.0,
                Message::MidiOffset,
            ));
        }
        c.into()
    }

    fn layout_section(&self) -> Element<'_, Message> {
        let layout = &self.project.layout.layout;
        let presets: Vec<String> = LAYOUT_PRESETS.iter().map(|p| ui::sentence(p.name)).collect();
        let current = LAYOUT_PRESETS.iter().find(|p| layout.matches(p)).map(|p| ui::sentence(p.name));
        let mut c = column![field(ui::caption("Пресет"), ui::under(ui::pick(presets, current, |n: String| Message::LayoutPreset(n.to_uppercase())).placeholder("Своя"), false))].spacing(S3);
        let mut zones = column![ui::caption("Зоны сверху вниз")].spacing(S1);
        for (i, zone) in layout.order.iter().enumerate() {
            let visible = !layout.hidden.contains(zone);
            let z = *zone;
            zones = zones.push(
                row![
                    ui::check(ui::sentence(zone.label()), visible).on_toggle(move |v| Message::ZoneVisible(z, v)),
                    Space::new().width(Length::Fill),
                    ui::hint(ui::icon_btn(Icon::Up, i > 0, H_SM).on_press_maybe((i > 0).then_some(Message::ZoneMove(i, -1))), "Выше"),
                    ui::hint(ui::icon_btn(Icon::Down, i < 2, H_SM).on_press_maybe((i < 2).then_some(Message::ZoneMove(i, 1))), "Ниже"),
                ]
                .align_y(Alignment::Center),
            );
        }
        c = c.push(zones);
        let shares = layout.visible_shares();
        for pair in shares.windows(2) {
            let (a, b) = (pair[0].0, pair[1].0);
            let total = pair[0].2 + pair[1].2;
            let frac = pair[0].2 / total.max(1e-3);
            let name = format!("{} | {}", ui::sentence(a.label()), ui::sentence(b.label()));
            c = c.push(slider_fmt(ui::caption(name).into(), frac, format!("{:.0} / {:.0}", frac * 100.0, (1.0 - frac) * 100.0), 0.1..=0.9, 0.01, move |v| Message::Split(a, b, v * total)));
        }
        let gap = self.project.layout.gap;
        c = c.push(slider_fmt(ui::caption_hint("Отступ между зонами".into(), "В пикселях кадра 1080 × 1920"), gap, ui::unit(format!("{:.0}", gap * 1920.0), "px"), 0.0..=0.05, 0.001, Message::Gap));
        c = c.push(slider_pct("Растушёвка краёв", Some("Мягкий переход между соседними зонами"), self.project.layout.feather / 0.25, 0.0..=1.0, |v| Message::Feather(v * 0.25)));
        c.into()
    }

    fn theme_section(&self) -> Element<'_, Message> {
        let t = &self.project.theme;
        let presets: Vec<String> = THEME_PRESETS.iter().map(|p| ui::sentence(p.name)).collect();
        let current = t.matching_preset().map(|p| ui::sentence(p.name));
        let built = t.build();
        let swatch = |name: &'static str, c: [f32; 3]| column![ui::chip(srgb(c)), ui::caption(name)].spacing(S1).width(Length::Fill);
        let mut accents = row![].spacing(S1);
        for (h, c) in ACCENT_SWATCHES {
            let color = srgb(ThemeSettings { accent: loopviz_core::theme::Oklch { h, c, l: t.accent.l }, ..*t }.build().accent);
            let selected = (t.accent.h - h).abs() < 1.0 && (t.accent.c - c).abs() < 0.005;
            accents = accents.push(
                button(Space::new().width(Length::Fill).height(H_SM))
                    .width(Length::Fill)
                    .padding(0)
                    .style(move |_, status| button::Style {
                        background: Some(color.into()),
                        border: iced::Border {
                            color: if selected { ui::p().ink } else if status == button::Status::Hovered { ui::p().faint } else { Color { a: 0.15, ..ui::p().ink } },
                            width: if selected || status == button::Status::Hovered { 2.0 } else { 1.0 },
                            radius: 0.0.into(),
                        },
                        ..Default::default()
                    })
                    .on_press(Message::AccentSwatch(h, c)),
            );
        }
        let fine_open = !self.collapsed.contains("theme-fine");
        let mut c = column![
            field(ui::caption("Пресет"), ui::under(ui::pick(presets, current, |n: String| Message::ThemePreset(n.to_uppercase())).placeholder("Своя"), false)),
            row![swatch("Бумага", built.bg), swatch("Тушь", built.ink), swatch("Акцент", built.accent), swatch("Свечение", built.accent_glow)].spacing(S2),
            field(ui::caption("Цвет акцента"), accents),
            slider_pct("Оттенок бумаги", Some("Насколько бумага и тушь окрашены акцентом"), t.paper_tint, 0.0..=1.0, Message::PaperTint),
            slider_pct("Свечение акцента", None, t.glow, 0.0..=1.0, Message::ThemeGlow),
            ui::link(if fine_open { "Скрыть тонкую настройку" } else { "Тонкая настройка акцента" }).on_press(Message::ToggleSection("theme-fine")),
        ]
        .spacing(S3);
        if fine_open {
            c = c.push(slider_pct("Светлота", Some("Ось L цвета OKLCH"), (t.accent.l - 0.2) / 0.75, 0.0..=1.0, |v| Message::AccentL(0.2 + v * 0.75)));
            c = c.push(slider_pct("Насыщенность", Some("Ось C цвета OKLCH"), t.accent.c / 0.3, 0.0..=1.0, |v| Message::AccentC(v * 0.3)));
            c = c.push(slider_fmt(ui::caption_hint("Тон".into(), "Ось H цвета OKLCH, в градусах"), t.accent.h, format!("{:.0}°", t.accent.h), 0.0..=360.0, 1.0, Message::AccentH));
        }
        c.into()
    }

    fn post_section(&self) -> Element<'_, Message> {
        let p = &self.project.post;
        let mut c = column![
            slider_pct("Зерно", Some("Плёночный шум поверх кадра"), p.grain, 0.0..=1.0, Message::Grain),
            slider_pct("Размер зерна", None, p.grain_size, 0.0..=1.0, Message::GrainSize),
            slider_pct("Виньетка", Some("Затемнение краёв кадра"), p.vignette, 0.0..=1.0, Message::Vignette),
            slider_pct("Ореол", Some("Мягкое свечение вокруг ярких мест (bloom)"), p.bloom_strength, 0.0..=1.0, Message::Bloom),
            slider_pct("Радиус ореола", None, p.bloom_radius, 0.0..=1.0, Message::BloomRadius),
        ]
        .spacing(S3);
        for slot in Slot::ZONES {
            c = c.push(slider_pct(&format!("Ореол зоны «{}»", ui::sentence(slot.label())), None, p.slot_glow.get(slot), 0.0..=1.0, move |v| Message::SlotGlow(slot, v)));
        }
        c.into()
    }

    fn mods_section(&self) -> Element<'_, Message> {
        let user: Vec<&CatalogEntry> = self.catalog.iter().filter(|e| !e.builtin).collect();
        let mut c = column![
            row![
                ui::icon_action(Icon::Plus, "ДОБАВИТЬ", true).on_press(Message::InstallMod),
                ui::hint(ui::icon_action(Icon::Refresh, "ПЕРЕЧИТАТЬ", false).on_press(Message::ReloadMods), "Изменения в папке модов подхватываются и сами, раз в секунду"),
                Space::new().width(Length::Fill),
                ui::hint(ui::icon_btn(Icon::Folder, true, H_SM).on_press(Message::RevealMods), "Открыть папку модов"),
            ]
            .align_y(Alignment::Center),
            ui::caption("Мод — папка с manifest.json и index.js. Как писать моды: examples/mods/README.md"),
        ]
        .spacing(S3);
        if user.is_empty() && self.mod_problems.is_empty() {
            c = c.push(ui::caption("Своих модов пока нет"));
        }
        for e in user {
            let in_use = self.module_id(e.slot).as_deref() == Some(e.id.as_str());
            let mut card = column![
                ui::hline(),
                value_row(ui::strong(ui::clip(&e.name, 24)).into(), format!("{} · {}", ui::sentence(e.slot.label()), e.version)),
            ]
            .spacing(S2);
            if in_use {
                if let Some(err) = self.scene_errors.get(&e.slot) {
                    card = card.push(ui::error(err.clone()));
                }
            }
            let choose: Element<'_, Message> = if in_use { ui::caption("Выбран").into() } else { ui::link("Выбрать").on_press(Message::SelectModule(e.slot, e.id.clone())).into() };
            card = card.push(row![choose, ui::link("Удалить").on_press(Message::AskRemoveMod(e.id.clone()))].spacing(S4));
            c = c.push(card);
        }
        for p in &self.mod_problems {
            c = c.push(column![ui::hline(), ui::label(p.folder.clone()), ui::error(p.error.clone())].spacing(S2));
        }
        c.into()
    }

    // ---------- инспектор ----------

    fn thumb(&self, id: &str, w: f32) -> Element<'_, Message> {
        let h = w * thumbs::H as f32 / thumbs::W as f32;
        match self.thumbs.get(id) {
            Some(handle) => image(handle.clone()).width(w).height(h).into(),
            None => container(ui::caption("нет превью")).width(w).height(h).center(Length::Fill).style(|_| iced::widget::container::Style::default().background(ui::p().stage)).into(),
        }
    }

    fn right_panel(&self) -> Element<'_, Message> {
        // Сегменты одного переключателя стоят вплотную.
        let mut tabs = row![];
        for slot in Slot::ALL {
            // Доли по длине подписи: колонка заполнена целиком, и «АНИМАЦИЯ» помещается и в узкой колонке.
            let portion = slot.label().chars().count() as u16 + 3;
            tabs = tabs.push(ui::tab_alert(slot.label(), slot == self.selected_slot, self.scene_errors.contains_key(&slot)).width(Length::FillPortion(portion)).on_press(Message::SelectSlot(slot)));
        }
        let slot = self.selected_slot;
        let current_id = self.module_id(slot);
        let current = current_id.as_ref().and_then(|id| self.entry(id));
        let mut c = column![
            container(row![ui::title("Слой"), Space::new().width(Length::Fill), ui::caption("или щелчок по зоне превью")].align_y(Alignment::Center)).padding([S4, 0.0]),
            tabs,
        ]
        .spacing(S3)
        .padding(Padding { top: 0.0, bottom: S6, left: S4, right: S4 });
        if Slot::ZONES.contains(&slot) && self.project.layout.layout.hidden.contains(&slot) {
            c = c.push(row![ui::warn("Зона скрыта в раскладке"), Space::new().width(Length::Fill), ui::action("ПОКАЗАТЬ").on_press(Message::ZoneVisible(slot, true))].align_y(Alignment::Center));
        }
        match current {
            Some(e) => {
                c = c.push(
                    row![
                        self.thumb(&e.id, 54.0),
                        column![
                            ui::strong(ui::clip(&e.name, 26)),
                            ui::caption(e.description.clone()),
                            ui::icon_action(if self.picker_open { Icon::ChevronUp } else { Icon::ChevronDown }, if self.picker_open { "СКРЫТЬ СПИСОК" } else { "СМЕНИТЬ МОДУЛЬ" }, true).on_press(Message::TogglePicker),
                        ]
                        .spacing(S1),
                    ]
                    .spacing(S3),
                );
            }
            None => c = c.push(ui::caption(if slot == Slot::Overlay { "Текстовый слой выключен: выберите модуль" } else { "Слой выключен: выберите модуль" })),
        }
        if self.picker_open || current.is_none() {
            c = c.push(self.module_grid(slot, current_id.as_deref()));
        }
        if let Some(err) = self.scene_errors.get(&slot) {
            c = c.push(ui::error(err.clone()));
        }
        if let (Some(id), Some(e)) = (current_id.as_ref(), current) {
            let values = self.project.modules.params(slot, id);
            c = c.push(Space::new().height(S3));
            c = c.push(ui::hline());
            c = c.push(self.params(&e.params, &values));
            c = c.push(ui::hline());
            let hide: Element<'_, Message> = if slot == Slot::Overlay {
                ui::action("ВЫКЛЮЧИТЬ ТЕКСТ").on_press(Message::ClearSlot(slot)).into()
            } else {
                ui::action("СКРЫТЬ ЗОНУ").on_press_maybe((!self.project.layout.layout.hidden.contains(&slot)).then_some(Message::ZoneVisible(slot, false))).into()
            };
            c = c.push(row![ui::icon_action(Icon::Reset, "СБРОСИТЬ", true).on_press(Message::ResetParams), Space::new().width(Length::Fill), hide].align_y(Alignment::Center));
        }
        ui::scroll(c).into()
    }

    /// Сетка модулей слоя: три равные колонки, подписи в одну строку.
    fn module_grid(&self, slot: Slot, current: Option<&str>) -> Element<'_, Message> {
        let options: Vec<&CatalogEntry> = self.catalog.iter().filter(|e| e.slot == slot && (!e.hidden || current == Some(e.id.as_str()))).collect();
        let cell = ((self.col() - 1.0 - 2.0 * S4 - 2.0 * S2) / 3.0 - 2.0 * S1).floor();
        // Имена модулей набраны заглавными: знак шире строчного.
        let chars = (cell / 7.6) as usize;
        let mut grid = column![].spacing(S2);
        for chunk in options.chunks(3) {
            let mut r = row![].spacing(S2);
            for e in chunk {
                let name = if e.builtin { e.name.clone() } else { format!("{} · мод", e.name) };
                r = r.push(
                    container(ui::hint(
                        ui::card(column![self.thumb(&e.id, cell), text(ui::clip(&name, chars)).size(ui::T_LABEL).line_height(iced::widget::text::LineHeight::Absolute(16.0.into())).wrapping(iced::widget::text::Wrapping::None)].spacing(S1), current == Some(e.id.as_str()))
                            .on_press(Message::SelectModule(slot, e.id.clone())),
                        if e.description.is_empty() { "Без описания" } else { e.description.as_str() },
                    ))
                    .width(Length::FillPortion(1)),
                );
            }
            for _ in chunk.len()..3 {
                r = r.push(Space::new().width(Length::FillPortion(1)));
            }
            grid = grid.push(r);
        }
        grid.into()
    }

    /// Контролы по схеме параметров мода.
    fn params<'a>(&'a self, schema: &'a Value, values: &serde_json::Map<String, Value>) -> Element<'a, Message> {
        let mut c: Column<'a, Message> = column![].spacing(S3);
        let Some(obj) = schema.as_object() else { return c.into() };
        for (key, spec) in obj {
            let kind = spec["kind"].as_str().unwrap_or("");
            let name = ui::sentence(spec["label"].as_str().unwrap_or(key));
            let value = values.get(key).cloned().unwrap_or_else(|| spec["default"].clone());
            let k = key.clone();
            let ctl: Element<'a, Message> = match kind {
                "slider" => {
                    let (min, max) = (spec["min"].as_f64().unwrap_or(0.0) as f32, spec["max"].as_f64().unwrap_or(1.0) as f32);
                    let step = spec["step"].as_f64().unwrap_or(0.01) as f32;
                    let v = value.as_f64().unwrap_or(min as f64) as f32;
                    slider_row(&name, v.clamp(min, max), min..=max, step, move |x| Message::SetParam(k.clone(), Value::from(x as f64)))
                }
                "toggle" => ui::check(name, value.as_bool().unwrap_or(false)).on_toggle(move |x| Message::SetParam(k.clone(), Value::from(x))).into(),
                "select" | "font" => {
                    let opts: Vec<String> = if kind == "font" {
                        FAMILY_NAMES.iter().map(|s| s.to_string()).collect()
                    } else {
                        spec["options"].as_array().map(|a| a.iter().filter_map(|o| o.as_str().map(String::from)).collect()).unwrap_or_default()
                    };
                    let cur = value.as_str().map(String::from);
                    field(ui::caption(name), ui::under(ui::pick(opts, cur, move |x| Message::SetParam(k.clone(), Value::from(x))), false))
                }
                "color" => {
                    let s = value.as_str().unwrap_or("").to_string();
                    let swatch: Element<'a, Message> = match parse_hex(&s) {
                        Some(c) => ui::chip(c).width(H_SM).height(H_SM).into(),
                        None => Space::new().width(H_SM).into(),
                    };
                    field(ui::caption(name), row![swatch, ui::under(ui::input("#rrggbb", &s).font(ui::NUM).on_input(move |x| Message::SetParam(k.clone(), Value::from(x))), false)].spacing(S2).align_y(Alignment::Center))
                }
                "text" => field(ui::caption(name), ui::under(ui::input("", value.as_str().unwrap_or("")).on_input(move |x| Message::SetParam(k.clone(), Value::from(x))), false)),
                "image" => {
                    let k2 = k.clone();
                    let has = value.as_str().is_some_and(|s| !s.is_empty());
                    field(
                        ui::caption(name),
                        row![
                            ui::icon_action(Icon::Plus, if has { "ЗАМЕНИТЬ" } else { "ВЫБРАТЬ" }, true).on_press(Message::PickImage(k.clone())),
                            ui::action("УБРАТЬ").on_press_maybe(has.then(|| Message::SetParam(k2, Value::from("")))),
                        ]
                        .align_y(Alignment::Center),
                    )
                }
                _ => ui::caption(format!("{name}: вид «{kind}» не поддержан")).into(),
            };
            c = c.push(ctl);
        }
        c.into()
    }

    // ---------- транспорт: пуск и время | волна под сценой | длина и такты ----------

    fn transport(&self) -> Element<'_, Message> {
        let col = self.col();
        let tl = self.project.timeline();
        let f = self.project.timeline.fragment;
        let wave = canvas(Waveform {
            peaks: self.peaks.clone(),
            duration: self.analysis.as_ref().map_or(0.0, |a| a.duration),
            fragment: (f.start_sec, f.end_sec),
            playhead: f.start_sec + self.time(),
            bar: tl.seconds_per_bar(),
            snap: tl.snap_to_bars,
            loading: self.audio_loading.is_some(),
        })
        .width(Length::Fill)
        .height(Length::Fill);
        let wave: Element<'_, Message> = Element::from(wave).map(Message::Wave);
        let repeats = matches!(tl.duration, DurationMode::Repeats { .. });
        let length_field = if repeats { NumField::Repeats } else { NumField::Seconds };
        let play = ui::solid(if self.playing() { "ПАУЗА" } else { "ПУСК" }, H_SM).width(72).on_press_maybe(self.player.as_ref().map(|_| Message::PlayPause));
        let play: Element<'_, Message> = if self.player.is_some() { ui::hint(play, "Пробел · стрелки влево и вправо — на долю, с Shift — на такт") } else { ui::hint(play, "Сначала добавьте аудио") };
        let left = column![
            row![play, ui::outline("СТОП", H_SM).width(72).on_press_maybe(self.player.as_ref().map(|_| Message::Stop))].spacing(S2),
            row![ui::display(format!("{:05.2}", self.time()).replace('.', ",")), ui::num(format!("/ {}", ui::unit(ui::num_fmt(tl.fragment_length(), 2), "с"))).color(ui::p().muted)].spacing(S2).align_y(Alignment::End),
            ui::caption("Пробел — пуск · стрелки — доля"),
        ]
        .spacing(S1);
        let middle = column![ui::caption("Протяните — новый фрагмент · тяните край — сдвиг · щелчок — перемотка"), container(wave).padding(1).style(|_| iced::widget::container::Style {
            border: iced::Border { color: ui::p().line, width: 1.0, radius: 0.0.into() },
            background: Some(ui::p().stage.into()),
            ..Default::default()
        })]
        .spacing(S1);
        let bars_now = tl.fragment_bars();
        let mut bar_buttons = row![ui::caption("Тактов"), Space::new().width(Length::Fill)].align_y(Alignment::Center);
        for n in [1u32, 2, 4, 8] {
            let selected = (bars_now - n as f32).abs() < 0.05;
            bar_buttons = bar_buttons.push(ui::hint(ui::tab(n.to_string(), selected).width(H_SM).on_press_maybe(self.analysis.as_ref().map(|_| Message::FragmentBars(n))), "Фрагмент из N тактов от его начала"));
        }
        let total: Element<'_, Message> = if self.field_invalid(length_field) {
            ui::error(length_field.hint())
        } else {
            value_row(ui::caption("Ролик").into(), ui::unit(ui::num_fmt(tl.total_duration(), 2), "с"))
        };
        let right = column![
            row![
                ui::tab("ПОВТОРЫ", repeats).width(72).on_press(Message::DurationRepeats(true)),
                ui::tab("СЕКУНДЫ", !repeats).width(72).on_press(Message::DurationRepeats(false)),
                Space::new().width(S3),
                self.num_input(length_field, "—", 48.0),
                Space::new().width(S1),
                ui::caption(if repeats { "раз" } else { "с" }),
            ]
            .align_y(Alignment::Center),
            total,
            row![ui::check("Привязка к тактам", tl.snap_to_bars).on_toggle(Message::Snap), Space::new().width(Length::Fill)].align_y(Alignment::Center),
            bar_buttons,
        ]
        .spacing(S1);
        let bar = row![
            container(left).width(col - 1.0).height(Length::Fill).padding([S4, S4]),
            ui::vline(),
            container(middle).width(Length::Fill).height(Length::Fill).padding([S4, S6]),
            ui::vline(),
            container(right).width(col - 1.0).height(Length::Fill).padding([S2, S4]),
        ];
        column![ui::hline(), ui::surface(bar).height(BOTTOM - 1.0)].into()
    }
}

fn parse_hex(s: &str) -> Option<Color> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(Color::from_rgb8((v >> 16) as u8, (v >> 8) as u8, v as u8))
}
