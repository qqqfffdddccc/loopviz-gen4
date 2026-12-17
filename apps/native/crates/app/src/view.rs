//! Вид приложения: верхняя полоса (проект, отмена, экспорт), левая панель настроек, сцена с превью,
//! инспектор справа, транспорт с волной внизу. Поверх — окна вопросов, уведомления и подсказки.
//! Цвета и виджеты с готовыми стилями — в `style.rs`.

use iced::widget::{canvas, column, container, image, mouse_area, opaque, row, shader, stack, text, Column, Space};
use iced::{Alignment, Color, Element, Length, Padding};
use loopviz_core::layout::{Slot, LAYOUT_PRESETS};
use loopviz_core::project::Resolution;
use loopviz_core::theme::{linear_to_srgb, ThemeSettings, THEME_PRESETS};
use loopviz_core::timeline::Duration as DurationMode;
use loopviz_mods::fonts::FAMILY_NAMES;
use serde_json::Value;

use crate::app::{App, Choice, Message, Modal, NumField, Pending, Recent, ToastKind, BOTTOM, LEFT, RIGHT, TOP};
use crate::catalog::CatalogEntry;
use crate::grid::{Guide, GridOverlay};
use crate::overlay::ZoneOverlay;
use crate::preview::Preview;
use crate::style::{self as ui, Edge};
use crate::thumbs;
use crate::waveform::Waveform;

/// Разделы левой панели (по ним работает LOOPVIZ_COLLAPSED).
pub const SECTIONS: [&str; 5] = ["ИСТОЧНИК", "РАСКЛАДКА", "ТЕМА", "ПОСТОБРАБОТКА", "МОДЫ"];

/// Внутренний отступ панелей.
const INSET: f32 = 16.0;

/// Тона акцента для быстрого выбора: (тон OKLCH, насыщенность).
const ACCENT_SWATCHES: [(f32, f32); 8] = [(30.0, 0.19), (55.0, 0.17), (85.0, 0.16), (140.0, 0.15), (190.0, 0.12), (245.0, 0.15), (290.0, 0.16), (345.0, 0.17)];

/// Ползунок с подписью и значением в нужном виде.
fn slider_fmt<'a>(name: Element<'a, Message>, value: f32, shown: String, range: std::ops::RangeInclusive<f32>, step: f32, on: impl Fn(f32) -> Message + 'a) -> Element<'a, Message> {
    column![row![name, Space::new().width(Length::Fill), ui::label(shown)].align_y(Alignment::Center), ui::slide(range, value, on).step(step)].spacing(2).into()
}

/// Ползунок с числом.
fn slider_row<'a>(name: &str, value: f32, range: std::ops::RangeInclusive<f32>, step: f32, on: impl Fn(f32) -> Message + 'a) -> Element<'a, Message> {
    let digits = if step >= 1.0 { 0 } else if step >= 0.1 { 1 } else { 2 };
    slider_fmt(ui::caption(ui::sentence(name)).into(), value, format!("{value:.digits$}"), range, step, on)
}

/// Ползунок с процентами и подсказкой.
fn slider_pct<'a>(name: &str, tip: Option<&'a str>, value: f32, range: std::ops::RangeInclusive<f32>, on: impl Fn(f32) -> Message + 'a) -> Element<'a, Message> {
    let label = match tip {
        Some(t) => ui::caption_hint(name.to_string(), t),
        None => ui::caption(name.to_string()).into(),
    };
    slider_fmt(label, value, format!("{:.0}%", value * 100.0), range, 0.01, on)
}

/// Поле с подписью сверху.
fn field<'a>(name: impl Into<Element<'a, Message>>, control: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    column![name.into(), control.into()].spacing(3).width(Length::Fill).into()
}

fn srgb(c: [f32; 3]) -> Color {
    Color::from_rgb(linear_to_srgb(c[0]), linear_to_srgb(c[1]), linear_to_srgb(c[2]))
}

/// Пункты выбора экспорта с понятными подписями.
#[derive(Clone, PartialEq)]
struct ResOpt(Resolution);

impl std::fmt::Display for ResOpt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            Resolution::Hd => "1080p · 1080×1920",
            Resolution::Uhd => "4K · 2160×3840",
        })
    }
}

#[derive(Clone, PartialEq)]
struct FpsOpt(u32);

impl std::fmt::Display for FpsOpt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} кадров/с", self.0)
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
    format!("{n} {w}")
}

impl App {
    /// Вид окна; LOOPVIZ_EXPLAIN=1 обводит границы раскладки каждого виджета (встроенный `explain` iced) для проверок вёрстки.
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

    /// Направляющие для слоя проверки вёрстки: края колонок, отступы, края полос и превью.
    fn grid_overlay(&self) -> GridOverlay {
        let (w, h) = (self.window.width, self.window.height);
        let g = |x: f32, edge: bool| Guide { x, label: format!("{x:.0}"), edge };
        let (pw, ph) = self.preview_size();
        let (lw, lh) = (pw as f32 / self.scale, ph as f32 / self.scale);
        if self.focus_mode {
            let top = (h - (lh + 2.0 + 4.0 + crate::app::STAGE_CAPTION)) / 2.0;
            return GridOverlay { guides: vec![], rows: vec![], preview: Some(iced::Rectangle { x: (w - lw) / 2.0, y: top, width: lw, height: lh }) };
        }
        let guides = vec![g(INSET, false), g(LEFT - INSET, false), g(LEFT, true), g(w - RIGHT, true), g(w - RIGHT + INSET, false), g(w - INSET, false)];
        let stage_h = h - TOP - BOTTOM;
        let top = TOP + (stage_h - (lh + 2.0 + 4.0 + crate::app::STAGE_CAPTION)) / 2.0;
        let x = LEFT + (w - LEFT - RIGHT - lw) / 2.0;
        GridOverlay {
            guides,
            rows: vec![(TOP, format!("верх {TOP:.0}")), (h - BOTTOM, format!("транспорт {:.0}", h - BOTTOM))],
            preview: Some(iced::Rectangle { x, y: top + 1.0, width: lw, height: lh }),
        }
    }

    fn view_root(&self) -> Element<'_, Message> {
        let main: Element<'_, Message> = if self.focus_mode {
            self.center()
        } else {
            column![self.top_bar(), container(row![self.left_panel(), self.center(), self.right_panel()].height(Length::Fill)).height(Length::Fill), self.transport()].into()
        };
        // Слои поверх нужны только на время окон; уведомления живут под превью.
        if !(self.export_panel && !self.export.running) && self.modal.is_none() && !self.drag_hover {
            return main;
        }
        let mut layers = stack![main];
        if self.export_panel && !self.export.running {
            let close = mouse_area(Space::new().width(Length::Fill).height(Length::Fill)).on_press(Message::ToggleExportPanel);
            layers = layers.push(close);
            layers = layers.push(
                container(opaque(self.export_panel_view()))
                    .width(Length::Fill)
                    .align_x(Alignment::End)
                    .padding(Padding { top: TOP + 6.0, right: INSET, bottom: 0.0, left: 0.0 }),
            );
        }
        if let Some(m) = &self.modal {
            layers = layers.push(opaque(ui::scrim(self.modal_view(m))));
        }
        if self.drag_hover {
            layers = layers.push(
                container(
                    column![
                        text("ОТПУСТИТЕ ФАЙЛЫ").size(20).font(ui::UI_BOLD),
                        ui::caption("Аудио (WAV, MP3, FLAC, OGG, AIFF), MIDI или проект .loopviz"),
                    ]
                    .spacing(8)
                    .align_x(Alignment::Center),
                )
                .center(Length::Fill)
                .style(|_| iced::widget::container::Style {
                    background: Some(Color { a: 0.88, ..ui::PAPER }.into()),
                    border: iced::Border { color: ui::ACCENT, width: 3.0, radius: 0.0.into() },
                    ..Default::default()
                }),
            );
        }
        layers.into()
    }

    // ---------- верхняя полоса ----------

    fn top_bar(&self) -> Element<'_, Message> {
        let recent: Vec<Recent> = self.recent.iter().map(|p| Recent { path: p.clone() }).collect();
        let dirty: Element<'_, Message> = if self.dirty { text("не сохранено").size(ui::SMALL).color(ui::ACTION).into() } else { Space::new().width(Length::Shrink).into() };
        let left = row![
            row![ui::dot(ui::INK).width(10).height(10), text("LOOPVIZ").size(14).font(ui::UI_BOLD)].spacing(8).align_y(Alignment::Center),
            Space::new().width(12),
            ui::hint(ui::bare_input("Название проекта", &self.project.name).on_input(Message::Rename).width(200), "Имя проекта; из него же имя файла ролика"),
            dirty,
            Space::new().width(6),
            ui::hint(ui::ghost("НОВЫЙ").on_press(Message::NewProject), "Новый проект · Ctrl+N"),
            ui::hint(ui::ghost("ОТКРЫТЬ").on_press(Message::OpenProject), "Открыть проект · Ctrl+O"),
            ui::hint(ui::ghost("СОХРАНИТЬ").on_press(Message::SaveProject), "Сохранить · Ctrl+S"),
            ui::hint(ui::ghost("СОХРАНИТЬ КАК…").on_press(Message::SaveAs), "Сохранить в другой файл · Ctrl+Shift+S"),
            container(ui::pick(recent, None::<Recent>, Message::OpenRecent).placeholder("НЕДАВНИЕ")).width(130),
            Space::new().width(6),
            ui::hint(ui::icon("↶").on_press_maybe(self.can_undo().then_some(Message::Undo)), "Отменить · Ctrl+Z"),
            ui::hint(ui::icon("↷").on_press_maybe(self.can_redo().then_some(Message::Redo)), "Повторить · Ctrl+Shift+Z"),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        let bar = row![left, Space::new().width(Length::Fill), self.export_cluster()].spacing(8).align_y(Alignment::Center);
        ui::panel(container(bar).padding(ui::pad(0.0, INSET)).center_y(Length::Fill), Edge::Bottom).height(TOP).width(Length::Fill).into()
    }

    fn export_cluster(&self) -> Element<'_, Message> {
        if self.export.running {
            let status = if self.export.preparing { "Подбираю кодировщик…".to_string() } else { format!("{} / {} кадров", self.export.frame, self.export.frames) };
            return row![
                ui::strong("ЭКСПОРТ"),
                container(ui::progress(self.export.progress)).width(150),
                ui::meta(status),
                ui::quiet("ОТМЕНИТЬ").on_press(Message::CancelExport),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .into();
        }
        let e = &self.project.export;
        let settings = ui::hint(
            ui::ghost(format!("{} · {} · {} ▾", short_res(e.resolution), e.fps, short_codec(&e.codec))).on_press(Message::ToggleExportPanel),
            "Параметры экспорта",
        );
        let go = ui::accent("ЭКСПОРТ MP4").on_press_maybe(self.analysis.as_ref().map(|_| Message::StartExport));
        let go: Element<'_, Message> = if self.analysis.is_some() { ui::hint(go, "Сохранить ролик · Ctrl+E") } else { ui::hint(go, "Сначала добавьте аудио: по нему считается длина ролика") };
        row![settings, go].spacing(6).align_y(Alignment::Center).into()
    }

    fn export_panel_view(&self) -> Element<'_, Message> {
        let e = &self.project.export;
        let tl = self.project.timeline();
        let res = vec![ResOpt(Resolution::Hd), ResOpt(Resolution::Uhd)];
        let fps = vec![FpsOpt(30), FpsOpt(60)];
        let codecs = vec![CodecOpt("h264".into()), CodecOpt("hevc".into())];
        let body = column![
            ui::strong("ПАРАМЕТРЫ ЭКСПОРТА"),
            field(ui::caption("Размер кадра"), ui::pick(res, Some(ResOpt(e.resolution)), |r: ResOpt| Message::ExportResolution(r.0))),
            field(ui::caption("Частота кадров"), ui::pick(fps, Some(FpsOpt(e.fps)), |f: FpsOpt| Message::ExportFps(f.0))),
            field(ui::caption("Кодек"), ui::pick(codecs, Some(CodecOpt(e.codec.clone())), |c: CodecOpt| Message::ExportCodec(c.0))),
            row![ui::caption("Длина ролика"), Space::new().width(Length::Fill), ui::label(format!("{:.2} с", tl.total_duration()))],
            row![ui::caption("Примерный размер"), Space::new().width(Length::Fill), ui::label(format!("≈ {:.0} МБ", self.export_size_estimate().max(1.0)))],
            ui::meta("Кодирует видеокарта, если умеет; иначе процессор, это медленнее."),
            ui::accent("ЭКСПОРТ MP4").width(Length::Fill).on_press_maybe(self.analysis.as_ref().map(|_| Message::StartExport)),
        ]
        .spacing(12)
        .width(320);
        ui::floating(body, None).into()
    }

    fn toast_view<'a>(&'a self, t: &'a crate::app::Toast) -> Element<'a, Message> {
        let edge = match t.kind {
            ToastKind::Error => ui::DANGER,
            ToastKind::Success => ui::SUCCESS,
            ToastKind::Info => ui::INK,
        };
        let color = if t.kind == ToastKind::Error { ui::DANGER } else { ui::INK };
        let mut r = row![container(text(&t.text).size(ui::BASE).color(color)).max_width(460)].spacing(8).align_y(Alignment::Center);
        for (label, msg) in &t.actions {
            r = r.push(ui::ghost(label.as_str()).on_press(msg.clone()));
        }
        r = r.push(ui::icon("×").on_press(Message::DismissToast));
        container(r)
            .padding([4, 10])
            .style(move |_| iced::widget::container::Style {
                background: Some(ui::PAPER.into()),
                border: iced::Border { color: edge, width: 1.0, radius: 0.0.into() },
                shadow: iced::Shadow { color: Color { a: 0.2, ..ui::INK }, offset: iced::Vector::new(0.0, 6.0), blur_radius: 20.0 },
                ..Default::default()
            })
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
        let mut buttons = row![ui::solid(primary).on_press(Message::Answer(Choice::Save))].spacing(6);
        if let Some(s) = secondary {
            buttons = buttons.push(ui::ghost(s).on_press(Message::Answer(Choice::Discard)));
        }
        buttons = buttons.push(Space::new().width(Length::Fill)).push(ui::ghost("ОТМЕНА").on_press(Message::Answer(Choice::Cancel)));
        ui::floating(column![text(title).size(14).font(ui::UI_BOLD), ui::caption(body), Space::new().height(4), buttons].spacing(10).width(440), None).into()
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
            layers = layers.push(container(self.empty_state()).center(Length::Fill).style(|_| iced::widget::container::Style::default().background(Color { a: 0.72, ..ui::PAPER })));
        } else if self.midi_model.is_none() && !self.project.layout.layout.hidden.contains(&Slot::Midi) {
            if let Some(r) = self.project.layout.layout.slot_rects(lw, lh, self.project.layout.gap * lh).into_iter().find(|r| r.slot == Slot::Midi) {
                let card = ui::floating(
                    column![
                        ui::strong("ЗДЕСЬ НОТЫ ИЗ MIDI"),
                        ui::caption("Добавьте MIDI той же партии или скройте зону."),
                        row![ui::solid("[+] MIDI").on_press(Message::OpenMidi), ui::ghost("СКРЫТЬ ЗОНУ").on_press(Message::ZoneVisible(Slot::Midi, false))].spacing(6),
                    ]
                    .spacing(8),
                    Some(ui::LINE),
                )
                .padding(12)
                .max_width(lw - 24.0);
                layers = layers.push(column![Space::new().height(r.rect.y), container(card).width(Length::Fill).height(r.rect.h).center(Length::Fill)]);
            }
        }
        let caption: Element<'_, Message> = if let Some(t) = &self.toast {
            // Уведомление встаёт под превью, на место служебной строки.
            self.toast_view(t)
        } else if self.focus_mode {
            row![
                ui::solid(if self.playing() { "ПАУЗА" } else { "ПУСК" }).on_press_maybe(self.player.as_ref().map(|_| Message::PlayPause)),
                text(format!("{:05.2} / {:.2} с", self.time(), self.project.timeline().fragment_length())).size(ui::BASE).font(ui::UI_BOLD),
                Space::new().width(Length::Fill),
                ui::quiet("[⤡] ВЕРНУТЬ ПАНЕЛИ · ESC").on_press(Message::ToggleFocus),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .width(lw.max(320.0))
            .into()
        } else {
            row![ui::meta(format!("ПРЕВЬЮ · {}", self.fps.text)), Space::new().width(Length::Fill), ui::quiet("[⤢] КРУПНО · F").on_press(Message::ToggleFocus)].align_y(Alignment::Center).width(lw.max(240.0)).into()
        };
        ui::stage(column![ui::sheet(layers), container(caption).height(crate::app::STAGE_CAPTION).center_y(crate::app::STAGE_CAPTION)].spacing(4).align_x(Alignment::Center)).into()
    }

    fn empty_state(&self) -> Element<'_, Message> {
        ui::floating(
            column![
                text("ДОБАВЬТЕ ЛУП").size(16).font(ui::UI_BOLD),
                ui::caption("Аудио задаёт звук и длину ролика. MIDI той же партии оживляет зону нот."),
                row![ui::solid("[+] АУДИО").on_press(Message::OpenAudio), ui::ghost("[+] MIDI").on_press(Message::OpenMidi)].spacing(6),
                ui::meta("Или перетащите файлы в окно: WAV, MP3, FLAC, OGG, AIFF, MIDI, .loopviz"),
            ]
            .spacing(12),
            Some(ui::LINE),
        )
        .max_width(300)
        .into()
    }

    /// Раздел левой панели: заголовок сворачивает и разворачивает тело.
    fn section<'a>(&'a self, name: &'static str, body: impl FnOnce() -> Element<'a, Message>) -> Element<'a, Message> {
        let open = !self.collapsed.contains(name);
        let mut c = column![ui::section_head(name, open).on_press(Message::ToggleSection(name))];
        if open {
            c = c.push(container(body()).padding(Padding { top: 4.0, bottom: 16.0, left: 0.0, right: 0.0 }));
        }
        column![c, ui::hline()].into()
    }

    // ---------- левая панель ----------

    fn left_panel(&self) -> Element<'_, Message> {
        let col = column![
            self.section("ИСТОЧНИК", || self.source_section()),
            self.section("РАСКЛАДКА", || self.layout_section()),
            self.section("ТЕМА", || self.theme_section()),
            self.section("ПОСТОБРАБОТКА", || self.post_section()),
            self.section("МОДЫ", || self.mods_section()),
        ]
        .padding(Padding { top: 4.0, bottom: 12.0, left: INSET, right: INSET });
        ui::panel(ui::scroll(col), Edge::Right).width(LEFT).into()
    }

    /// Числовое поле с черновиком: красная рамка и подсказка, пока значение не проходит проверку.
    fn num_input(&self, f: NumField, placeholder: &str) -> iced::widget::TextInput<'_, Message> {
        ui::checked_input(placeholder, &self.field_text(f), self.field_invalid(f)).on_input(move |s| Message::Draft(f, s)).on_submit(Message::DraftDone(f))
    }

    fn source_section(&self) -> Element<'_, Message> {
        let audio: Element<'_, Message> = match (&self.audio_loading, &self.project.media.audio, &self.analysis) {
            (Some(name), _, _) => ui::caption(format!("Разбираю «{name}»…")).into(),
            (None, Some(m), Some(a)) => row![ui::label(m.name.clone()), Space::new().width(Length::Fill), ui::meta(format!("{:.2} с", a.duration))].into(),
            (None, Some(m), None) => ui::label(m.name.clone()).into(),
            _ => ui::caption("не выбрано").into(),
        };
        let midi: Element<'_, Message> = match (&self.project.media.midi, &self.midi_model) {
            (Some(m), Some(model)) => row![ui::label(m.name.clone()), Space::new().width(Length::Fill), ui::meta(plural(model.notes.len() as u32, "нота", "ноты", "нот"))].into(),
            _ => ui::caption("не выбран: зона нот будет пустой").into(),
        };
        let file = |kind: &'static str, value: Element<'static, Message>| -> Element<'static, Message> { row![container(ui::caption(kind)).width(52), value].align_y(Alignment::Center).into() };
        let mut c = column![
            row![ui::ghost("[+] АУДИО").on_press(Message::OpenAudio), ui::ghost("[+] MIDI").on_press(Message::OpenMidi)].spacing(4),
            file("Аудио", audio),
            file("MIDI", midi),
        ]
        .spacing(8);
        if let Some(e) = &self.source_error {
            c = c.push(ui::error(e.clone()));
        }
        if let Some(m) = &self.midi_model {
            if m.tracks.len() > 1 {
                let sel = self.project.source.selected_tracks.clone();
                let mut tracks = column![ui::caption("Дорожки MIDI")].spacing(6);
                for t in &m.tracks {
                    let on = sel.as_ref().is_none_or(|s| s.contains(&t.index));
                    let idx = t.index;
                    tracks = tracks.push(ui::check(format!("{} · {}", t.name, plural(t.note_count as u32, "нота", "ноты", "нот")), on).on_toggle(move |v| Message::ToggleTrack(idx, v)));
                }
                c = c.push(tracks);
            }
        }
        let origin = if self.project.source.bpm_from_midi { " · из MIDI" } else if self.bpm_estimated { " · оценка" } else { "" };
        let bpm_label = ui::caption_hint(
            format!("Темп{origin}"),
            "От темпа зависят такты на волне, привязка фрагмента и движение модулей. Оценка по звуку бывает вдвое меньше или больше: поправьте кнопками ×2 и ÷2 или настучите темп кнопкой ТАП.",
        );
        let bpm = column![
            bpm_label,
            row![
                self.num_input(NumField::Bpm, "120").width(70),
                ui::hint(ui::icon("×2").width(30).on_press(Message::BpmScale(2.0)), "Удвоить темп"),
                ui::hint(ui::icon("÷2").width(30).on_press(Message::BpmScale(0.5)), "Уменьшить темп вдвое"),
                ui::hint(ui::ghost("ТАП").on_press(Message::TapTempo), "Нажимайте в такт музыке: темп считается после трёх нажатий"),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        ]
        .spacing(3);
        let beats = field(ui::caption("Долей в такте"), self.num_input(NumField::BeatsPerBar, "4").width(56));
        c = c.push(row![bpm, beats].spacing(14));
        for f in [NumField::Bpm, NumField::BeatsPerBar] {
            if self.field_invalid(f) {
                c = c.push(ui::error(format!("{}. Enter — вернуть прежнее значение.", f.hint())));
            }
        }
        if self.midi_model.is_some() {
            c = c.push(slider_fmt(
                ui::caption_hint("Сдвиг MIDI".into(), "Если ноты опережают звук или отстают, сдвиньте их здесь"),
                self.project.source.midi_offset_ms,
                format!("{:+.0} мс", self.project.source.midi_offset_ms),
                -500.0..=500.0,
                1.0,
                Message::MidiOffset,
            ));
        }
        c.into()
    }

    fn layout_section(&self) -> Element<'_, Message> {
        let layout = &self.project.layout.layout;
        let presets: Vec<String> = LAYOUT_PRESETS.iter().map(|p| p.name.to_string()).collect();
        let current = LAYOUT_PRESETS.iter().find(|p| layout.matches(p)).map(|p| p.name.to_string());
        let mut c = column![field(ui::caption("Пресет"), ui::pick(presets, current, Message::LayoutPreset).placeholder("СВОЯ"))].spacing(10);
        let mut zones = column![ui::caption("Зоны сверху вниз")].spacing(6);
        for (i, zone) in layout.order.iter().enumerate() {
            let visible = !layout.hidden.contains(zone);
            let z = *zone;
            zones = zones.push(
                row![
                    ui::check(ui::sentence(zone.label()), visible).on_toggle(move |v| Message::ZoneVisible(z, v)),
                    Space::new().width(Length::Fill),
                    ui::hint(ui::icon("↑").on_press_maybe((i > 0).then_some(Message::ZoneMove(i, -1))), "Выше"),
                    ui::hint(ui::icon("↓").on_press_maybe((i < 2).then_some(Message::ZoneMove(i, 1))), "Ниже"),
                ]
                .spacing(4)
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
        c = c.push(slider_fmt(ui::caption_hint("Отступ между зонами".into(), "В пикселях кадра 1080×1920"), gap, format!("{:.0} px", gap * 1920.0), 0.0..=0.05, 0.001, Message::Gap));
        c = c.push(slider_pct("Растушёвка краёв", Some("Мягкий переход между соседними зонами"), self.project.layout.feather / 0.25, 0.0..=1.0, |v| Message::Feather(v * 0.25)));
        c.into()
    }

    fn theme_section(&self) -> Element<'_, Message> {
        let t = &self.project.theme;
        let presets: Vec<String> = THEME_PRESETS.iter().map(|p| p.name.to_string()).collect();
        let current = t.matching_preset().map(|p| p.name.to_string());
        let built = t.build();
        let swatch = |name: &'static str, c: [f32; 3]| column![ui::chip(srgb(c)), text(name).size(ui::TINY).color(ui::MUTED)].spacing(3).width(Length::Fill);
        let mut accents = row![].spacing(4);
        for (h, c) in ACCENT_SWATCHES {
            let color = srgb(ThemeSettings { accent: loopviz_core::theme::Oklch { h, c, l: t.accent.l }, ..*t }.build().accent);
            let selected = (t.accent.h - h).abs() < 1.0 && (t.accent.c - c).abs() < 0.005;
            accents = accents.push(
                iced::widget::button(Space::new().width(Length::Fill).height(20))
                    .width(Length::Fill)
                    .padding(0)
                    .style(move |_, status| iced::widget::button::Style {
                        background: Some(color.into()),
                        border: iced::Border {
                            color: if selected { ui::INK } else if status == iced::widget::button::Status::Hovered { ui::ACCENT_DEEP } else { Color { a: 0.15, ..ui::INK } },
                            width: if selected { 2.0 } else { 1.0 },
                            radius: 0.0.into(),
                        },
                        ..Default::default()
                    })
                    .on_press(Message::AccentSwatch(h, c)),
            );
        }
        let fine_open = !self.collapsed.contains("theme-fine");
        let mut c = column![
            field(ui::caption("Пресет"), ui::pick(presets, current, Message::ThemePreset).placeholder("СВОЯ")),
            row![swatch("БУМАГА", built.bg), swatch("ТУШЬ", built.ink), swatch("АКЦЕНТ", built.accent), swatch("СВЕЧЕНИЕ", built.accent_glow)].spacing(6),
            field(ui::caption("Цвет акцента"), accents),
            slider_pct("Оттенок бумаги", Some("Насколько бумага и тушь окрашены акцентом"), t.paper_tint, 0.0..=1.0, Message::PaperTint),
            slider_pct("Свечение акцента", None, t.glow, 0.0..=1.0, Message::ThemeGlow),
            ui::quiet(if fine_open { "ТОНКАЯ НАСТРОЙКА АКЦЕНТА ▴" } else { "ТОНКАЯ НАСТРОЙКА АКЦЕНТА ▾" }).on_press(Message::ToggleSection("theme-fine")),
        ]
        .spacing(10);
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
        .spacing(10);
        for slot in Slot::ZONES {
            c = c.push(slider_pct(&format!("Ореол зоны «{}»", ui::sentence(slot.label())), None, p.slot_glow.get(slot), 0.0..=1.0, move |v| Message::SlotGlow(slot, v)));
        }
        c.into()
    }

    fn mods_section(&self) -> Element<'_, Message> {
        let user: Vec<&CatalogEntry> = self.catalog.iter().filter(|e| !e.builtin).collect();
        let mut c = column![
            row![
                ui::ghost("[+] ДОБАВИТЬ").on_press(Message::InstallMod),
                ui::hint(ui::ghost("[↻] ПЕРЕЧИТАТЬ").on_press(Message::ReloadMods), "Изменения в папке модов подхватываются и сами, раз в секунду"),
                ui::ghost("[↗] ПАПКА").on_press(Message::RevealMods),
            ]
            .spacing(2)
            .wrap(),
            ui::meta("Мод — папка с manifest.json и index.js. Как писать моды: examples/mods/README.md"),
        ]
        .spacing(8);
        if user.is_empty() && self.mod_problems.is_empty() {
            c = c.push(ui::caption("Своих модов пока нет"));
        }
        for e in user {
            let in_use = self.module_id(e.slot).as_deref() == Some(e.id.as_str());
            let mut card = column![row![ui::strong(e.name.clone()), Space::new().width(Length::Fill), ui::meta(format!("{} · {}", ui::sentence(e.slot.label()), e.version))]].spacing(4);
            if in_use {
                if let Some(err) = self.scene_errors.get(&e.slot) {
                    card = card.push(ui::error(err.clone()));
                }
            }
            card = card.push(
                row![
                    if in_use { ui::quiet("ВЫБРАН") } else { ui::quiet("ВЫБРАТЬ").on_press(Message::SelectModule(e.slot, e.id.clone())) },
                    ui::quiet("УДАЛИТЬ").on_press(Message::AskRemoveMod(e.id.clone())),
                ]
                .spacing(4),
            );
            c = c.push(container(card).padding(8).style(|_| iced::widget::container::Style { border: iced::Border { color: ui::LINE, width: 1.0, radius: 0.0.into() }, ..Default::default() }));
        }
        for p in &self.mod_problems {
            c = c.push(column![ui::label(p.folder.clone()), ui::error(p.error.clone())].spacing(2));
        }
        c.into()
    }

    // ---------- инспектор ----------

    fn thumb(&self, id: &str, w: f32) -> Element<'_, Message> {
        let h = w * thumbs::H as f32 / thumbs::W as f32;
        match self.thumbs.get(id) {
            Some(handle) => image(handle.clone()).width(w).height(h).into(),
            None => container(Space::new()).width(w).height(h).style(|_| iced::widget::container::Style::default().background(ui::PAPER_DEEP)).into(),
        }
    }

    fn right_panel(&self) -> Element<'_, Message> {
        let mut tabs = row![].spacing(4);
        for slot in Slot::ALL {
            tabs = tabs.push(ui::tab_alert(slot.label(), slot == self.selected_slot, self.scene_errors.contains_key(&slot)).on_press(Message::SelectSlot(slot)));
        }
        let slot = self.selected_slot;
        let current_id = self.module_id(slot);
        let current = current_id.as_ref().and_then(|id| self.entry(id));
        let mut c = column![
            row![ui::strong("ИНСПЕКТОР").size(ui::SMALL), Space::new().width(Length::Fill), ui::meta("или щелчок по зоне превью")].align_y(Alignment::Center),
            tabs,
        ]
        .spacing(10)
        .padding(Padding { top: 10.0, bottom: 16.0, left: INSET, right: INSET });
        if Slot::ZONES.contains(&slot) && self.project.layout.layout.hidden.contains(&slot) {
            c = c.push(row![ui::error("Зона скрыта в раскладке"), Space::new().width(Length::Fill), ui::ghost("ПОКАЗАТЬ").on_press(Message::ZoneVisible(slot, true))].align_y(Alignment::Center));
        }
        match current {
            Some(e) => {
                c = c.push(
                    row![
                        self.thumb(&e.id, 54.0),
                        column![ui::strong(e.name.clone()), ui::meta(e.description.clone()), ui::ghost(if self.picker_open { "СКРЫТЬ СПИСОК ▴" } else { "СМЕНИТЬ МОДУЛЬ ▾" }).on_press(Message::TogglePicker)].spacing(4),
                    ]
                    .spacing(10),
                );
            }
            None => c = c.push(ui::caption(if slot == Slot::Overlay { "Текстовый слой выключен: выберите модуль" } else { "Слой выключен: выберите модуль" })),
        }
        if self.picker_open || current.is_none() {
            c = c.push(self.module_grid(slot, current_id.as_deref()));
        }
        if let Some(err) = self.scene_errors.get(&slot) {
            c = c.push(ui::error(format!("Ошибка модуля: {err}")));
        }
        if let (Some(id), Some(e)) = (current_id.as_ref(), current) {
            let values = self.project.modules.params(slot, id);
            c = c.push(ui::hline());
            c = c.push(self.params(&e.params, &values));
            let mut actions = row![ui::quiet("[↺] СБРОСИТЬ ПАРАМЕТРЫ").on_press(Message::ResetParams)].spacing(4);
            actions = actions.push(if slot == Slot::Overlay {
                ui::quiet("ВЫКЛЮЧИТЬ ТЕКСТ").on_press(Message::ClearSlot(slot))
            } else {
                ui::quiet("СКРЫТЬ ЗОНУ").on_press_maybe((!self.project.layout.layout.hidden.contains(&slot)).then_some(Message::ZoneVisible(slot, false)))
            });
            c = c.push(actions);
        }
        ui::panel(ui::scroll(c), Edge::Left).width(RIGHT).into()
    }

    /// Сетка модулей слоя с миниатюрами.
    fn module_grid(&self, slot: Slot, current: Option<&str>) -> Element<'_, Message> {
        let options: Vec<&CatalogEntry> = self.catalog.iter().filter(|e| e.slot == slot && (!e.hidden || current == Some(e.id.as_str()))).collect();
        let mut grid = column![].spacing(6);
        for chunk in options.chunks(3) {
            let mut r = row![].spacing(6);
            for e in chunk {
                let name = if e.builtin { e.name.clone() } else { format!("{} · мод", e.name) };
                r = r.push(ui::hint(
                    ui::card(column![self.thumb(&e.id, 76.0), text(name).size(ui::TINY).width(76)].spacing(3), current == Some(e.id.as_str())).on_press(Message::SelectModule(slot, e.id.clone())),
                    if e.description.is_empty() { "Без описания" } else { e.description.as_str() },
                ));
            }
            grid = grid.push(r);
        }
        grid.into()
    }

    /// Контролы по схеме параметров мода.
    fn params<'a>(&'a self, schema: &'a Value, values: &serde_json::Map<String, Value>) -> Element<'a, Message> {
        let mut c: Column<'a, Message> = column![].spacing(12);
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
                    field(ui::caption(name), ui::pick(opts, cur, move |x| Message::SetParam(k.clone(), Value::from(x))))
                }
                "color" => {
                    let s = value.as_str().unwrap_or("").to_string();
                    let swatch: Element<'a, Message> = match parse_hex(&s) {
                        Some(c) => ui::chip(c).width(26).height(26).into(),
                        None => Space::new().width(26).into(),
                    };
                    field(ui::caption(name), row![swatch, ui::input("#rrggbb", &s).on_input(move |x| Message::SetParam(k.clone(), Value::from(x)))].spacing(6).align_y(Alignment::Center))
                }
                "text" => field(ui::caption(name), ui::input("", value.as_str().unwrap_or("")).on_input(move |x| Message::SetParam(k.clone(), Value::from(x)))),
                "image" => {
                    let k2 = k.clone();
                    let has = value.as_str().is_some_and(|s| !s.is_empty());
                    field(
                        ui::caption(name),
                        row![
                            ui::ghost(if has { "[~] ЗАМЕНИТЬ" } else { "[+] ВЫБРАТЬ" }).on_press(Message::PickImage(k.clone())),
                            ui::quiet("УБРАТЬ").on_press_maybe(has.then(|| Message::SetParam(k2, Value::from("")))),
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center),
                    )
                }
                _ => ui::caption(format!("{name}: вид «{kind}» не поддержан")).into(),
            };
            c = c.push(ctl);
        }
        c.into()
    }

    // ---------- транспорт ----------

    fn transport(&self) -> Element<'_, Message> {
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
        let has_player = self.player.is_some();
        let play = ui::solid(if self.playing() { "ПАУЗА" } else { "ПУСК" }).width(86).on_press_maybe(self.player.as_ref().map(|_| Message::PlayPause));
        let play: Element<'_, Message> = if has_player { ui::hint(play, "Пробел · ←/→ на долю, Shift — на такт") } else { ui::hint(play, "Сначала добавьте аудио") };
        let bars_now = tl.fragment_bars();
        let mut bar_buttons = row![ui::caption("Тактов")].spacing(4).align_y(Alignment::Center);
        for n in [1u32, 2, 4, 8] {
            let selected = (bars_now - n as f32).abs() < 0.05;
            bar_buttons = bar_buttons.push(ui::hint(ui::tab(n.to_string(), selected).on_press_maybe(self.analysis.as_ref().map(|_| Message::FragmentBars(n))), "Фрагмент из N тактов от его начала"));
        }
        let length_row: Element<'_, Message> = if self.field_invalid(length_field) {
            ui::error(length_field.hint()).into()
        } else {
            ui::caption(format!("Ролик {:.2} с", tl.total_duration())).into()
        };
        let controls = column![
            row![
                play,
                ui::ghost("СТОП").on_press_maybe(self.player.as_ref().map(|_| Message::Stop)),
                Space::new().width(10),
                text(format!("{:05.2}", self.time())).size(18).font(ui::UI_BOLD),
                text(format!("/ {:.2} с", tl.fragment_length())).size(ui::BASE).color(ui::MUTED),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            row![
                ui::tab("ПОВТОРЫ", repeats).on_press(Message::DurationRepeats(true)),
                ui::tab("СЕКУНДЫ", !repeats).on_press(Message::DurationRepeats(false)),
                self.num_input(length_field, if repeats { "1" } else { "15" }).width(56),
                ui::caption(if repeats { "раз" } else { "с" }),
                Space::new().width(6),
                length_row,
            ]
            .spacing(4)
            .align_y(Alignment::Center),
            row![ui::check("Привязка к тактам", tl.snap_to_bars).on_toggle(Message::Snap), Space::new().width(Length::Fill), bar_buttons].spacing(8).align_y(Alignment::Center),
        ]
        .spacing(10)
        .width(LEFT + 160.0);
        let wave_box = container(wave).padding(1).style(|_| iced::widget::container::Style {
            border: iced::Border { color: ui::LINE, width: 1.0, radius: 0.0.into() },
            background: Some(ui::PAPER_DEEP.into()),
            ..Default::default()
        });
        let wave_col = column![ui::meta("Протяните по волне — новый фрагмент · тяните за край — сдвиг края · щелчок — перемотка"), wave_box].spacing(4);
        let body = row![controls, wave_col].spacing(INSET + 8.0).height(Length::Fill).align_y(Alignment::Center);
        ui::panel(container(body).padding(ui::pad(12.0, INSET)), Edge::Top).height(BOTTOM).width(Length::Fill).into()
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
