//! Вид приложения: верхняя полоса проекта, левая панель настроек, сцена с превью, инспектор справа, транспорт с волной внизу.
//! Цвета и виджеты с готовыми стилями — в `style.rs`.

use iced::widget::{canvas, column, container, row, shader, text, Column, Space};
use iced::{Alignment, Color, Element, Length};
use loopviz_core::layout::{Slot, LAYOUT_PRESETS};
use loopviz_core::project::Resolution;
use loopviz_core::theme::{linear_to_srgb, THEME_PRESETS};
use loopviz_core::timeline::Duration as DurationMode;
use loopviz_mods::fonts::FAMILY_NAMES;
use serde_json::Value;

use crate::app::{App, Message, BOTTOM, LEFT, RIGHT, TOP};
use crate::catalog::CatalogEntry;
use crate::preview::Preview;
use crate::style::{self as ui, Edge};
use crate::waveform::Waveform;

/// Разделы левой панели (по ним работает LOOPVIZ_COLLAPSED).
pub const SECTIONS: [&str; 6] = ["ИСТОЧНИК", "РАСКЛАДКА", "ТЕМА", "ПОСТОБРАБОТКА", "ЭКСПОРТ", "МОДЫ"];

/// Внутренний отступ панелей.
const INSET: f32 = 16.0;

/// Ползунок с подписью и значением.
fn slider_row<'a>(name: &str, value: f32, range: std::ops::RangeInclusive<f32>, step: f32, on: impl Fn(f32) -> Message + 'a) -> Element<'a, Message> {
    let digits = if step >= 1.0 { 0 } else if step >= 0.1 { 1 } else if step >= 0.01 { 2 } else { 3 };
    column![
        row![ui::caption(name.to_string()), Space::new().width(Length::Fill), ui::label(format!("{value:.digits$}"))].align_y(Alignment::Center),
        ui::slide(range, value, on).step(step),
    ]
    .spacing(2)
    .into()
}

/// Поле с подписью сверху.
fn field<'a>(name: impl ToString, control: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    column![ui::caption(name.to_string()), control.into()].spacing(3).width(Length::Fill).into()
}

fn srgb(c: [f32; 3]) -> Color {
    Color::from_rgb(linear_to_srgb(c[0]), linear_to_srgb(c[1]), linear_to_srgb(c[2]))
}

impl App {
    pub fn view(&self) -> Element<'_, Message> {
        let body = row![self.left_panel(), self.center(), self.right_panel()].height(Length::Fill);
        column![self.top_bar(), body, self.transport()].into()
    }

    fn top_bar(&self) -> Element<'_, Message> {
        let recent: Vec<String> = self.recent.iter().map(|p| p.display().to_string()).collect();
        let dirty: Element<'_, Message> = if self.dirty { ui::dot(ui::ACCENT).into() } else { Space::new().width(7).into() };
        let bar = row![
            row![ui::dot(ui::INK).width(10).height(10), text("LOOPVIZ").size(14).font(ui::UI_BOLD)].spacing(8).align_y(Alignment::Center),
            Space::new().width(14),
            dirty,
            ui::bare_input("Название проекта", &self.project.name).on_input(Message::Rename).width(220),
            Space::new().width(6),
            ui::ghost("НОВЫЙ").on_press(Message::NewProject),
            ui::ghost("ОТКРЫТЬ").on_press(Message::OpenProject),
            ui::ghost("СОХРАНИТЬ").on_press(Message::SaveProject),
            ui::ghost("СОХРАНИТЬ КАК").on_press(Message::SaveAs),
            container(ui::pick(recent, None::<String>, Message::OpenRecent).placeholder("НЕДАВНИЕ")).width(150),
            Space::new().width(Length::Fill),
            ui::caption(&self.status),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        ui::panel(container(bar).padding(ui::pad(0.0, INSET)).center_y(Length::Fill), Edge::Bottom).height(TOP).width(Length::Fill).into()
    }

    fn center(&self) -> Element<'_, Message> {
        let (pw, ph) = self.preview_size();
        let preview = shader(Preview { frame: self.frame.clone() }).width(pw as f32 / self.scale).height(ph as f32 / self.scale);
        ui::stage(column![ui::sheet(preview), text(format!("ПРЕВЬЮ · {}", self.fps.text)).size(ui::TINY).color(ui::MUTED)].spacing(10).align_x(Alignment::Center)).into()
    }

    /// Раздел левой панели: заголовок сворачивает и разворачивает тело.
    fn section<'a>(&'a self, name: &'static str, body: impl FnOnce() -> Element<'a, Message>) -> Element<'a, Message> {
        let open = !self.collapsed.contains(name);
        let mut c = column![ui::section_head(name, open).on_press(Message::ToggleSection(name))];
        if open {
            c = c.push(container(body()).padding(iced::Padding { top: 4.0, bottom: 16.0, left: 0.0, right: 0.0 }));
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
            self.section("ЭКСПОРТ", || self.export_section()),
            self.section("МОДЫ", || self.mods_section()),
        ]
        .padding(iced::Padding { top: 4.0, bottom: 12.0, left: INSET, right: INSET });
        ui::panel(ui::scroll(col), Edge::Right).width(LEFT).into()
    }

    fn source_section(&self) -> Element<'_, Message> {
        let file = |kind: &'static str, name: Option<String>| -> Element<'_, Message> {
            let value: Element<'_, Message> = match name {
                Some(n) => ui::label(n).into(),
                None => ui::caption("не загружен").into(),
            };
            row![container(ui::caption(kind)).width(52), value].align_y(Alignment::Center).into()
        };
        let mut c = column![
            row![ui::ghost("[+] АУДИО").on_press(Message::OpenAudio), ui::ghost("[+] MIDI").on_press(Message::OpenMidi)].spacing(4),
            file("АУДИО", self.project.media.audio.as_ref().map(|m| m.name.clone())),
            file("MIDI", self.project.media.midi.as_ref().map(|m| m.name.clone())),
        ]
        .spacing(8);
        if let Some(m) = &self.midi_model {
            let sel = self.project.source.selected_tracks.clone();
            let mut tracks = column![ui::caption("ДОРОЖКИ")].spacing(6);
            for t in &m.tracks {
                let on = sel.as_ref().is_none_or(|s| s.contains(&t.index));
                let idx = t.index;
                tracks = tracks.push(ui::check(format!("{} · {}", t.name, t.note_count), on).on_toggle(move |v| Message::ToggleTrack(idx, v)));
            }
            c = c.push(tracks);
        }
        let bpm_note = if self.project.source.bpm_from_midi { " · ИЗ MIDI" } else if self.bpm_estimated { " · ОЦЕНКА" } else { "" };
        c = c.push(
            row![
                field(format!("BPM{bpm_note}"), ui::input("120", &format!("{}", self.project.source.bpm)).on_input(Message::Bpm)),
                field("ДОЛЕЙ В ТАКТЕ", ui::input("4", &self.project.source.beats_per_bar.to_string()).on_input(Message::BeatsPerBar)),
            ]
            .spacing(10),
        );
        c = c.push(slider_row("СМЕЩЕНИЕ MIDI, МС", self.project.source.midi_offset_ms, -500.0..=500.0, 1.0, Message::MidiOffset));
        c.into()
    }

    fn layout_section(&self) -> Element<'_, Message> {
        let layout = &self.project.layout.layout;
        let presets: Vec<String> = LAYOUT_PRESETS.iter().map(|p| p.name.to_string()).collect();
        let current = LAYOUT_PRESETS.iter().find(|p| layout.matches(p)).map(|p| p.name.to_string());
        let mut c = column![field("ПРЕСЕТ", ui::pick(presets, current, Message::LayoutPreset).placeholder("СВОЯ"))].spacing(10);
        let mut zones = column![ui::caption("ЗОНЫ СВЕРХУ ВНИЗ")].spacing(6);
        for (i, zone) in layout.order.iter().enumerate() {
            let visible = !layout.hidden.contains(zone);
            let z = *zone;
            zones = zones.push(
                row![
                    ui::check(zone.label(), visible).on_toggle(move |v| Message::ZoneVisible(z, v)),
                    Space::new().width(Length::Fill),
                    ui::icon("↑").on_press_maybe((i > 0).then_some(Message::ZoneMove(i, -1))),
                    ui::icon("↓").on_press_maybe((i < 2).then_some(Message::ZoneMove(i, 1))),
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
            c = c.push(slider_row(&format!("ГРАНИЦА {} / {}", a.label(), b.label()), frac, 0.1..=0.9, 0.01, move |v| Message::Split(a, b, v * total)));
        }
        c = c.push(slider_row("ОТСТУП", self.project.layout.gap, 0.0..=0.05, 0.001, Message::Gap));
        c = c.push(slider_row("РАСТУШЁВКА", self.project.layout.feather, 0.0..=0.25, 0.01, Message::Feather));
        c.into()
    }

    fn theme_section(&self) -> Element<'_, Message> {
        let t = &self.project.theme;
        let presets: Vec<String> = THEME_PRESETS.iter().map(|p| p.name.to_string()).collect();
        let current = t.matching_preset().map(|p| p.name.to_string());
        let built = t.build();
        let swatch = |name: &'static str, c: [f32; 3]| column![ui::chip(srgb(c)), text(name).size(9).color(ui::MUTED)].spacing(3).width(Length::Fill);
        column![
            field("ПРЕСЕТ", ui::pick(presets, current, Message::ThemePreset).placeholder("СВОЯ")),
            row![swatch("БУМАГА", built.bg), swatch("ТУШЬ", built.ink), swatch("АКЦЕНТ", built.accent), swatch("СВЕЧЕНИЕ", built.accent_glow)].spacing(6),
            slider_row("АКЦЕНТ: СВЕТЛОТА", t.accent.l, 0.2..=0.95, 0.01, Message::AccentL),
            slider_row("АКЦЕНТ: НАСЫЩЕННОСТЬ", t.accent.c, 0.0..=0.3, 0.005, Message::AccentC),
            slider_row("АКЦЕНТ: ТОН", t.accent.h, 0.0..=360.0, 1.0, Message::AccentH),
            slider_row("БУМАГА", t.paper_tint, 0.0..=1.0, 0.01, Message::PaperTint),
            slider_row("СВЕЧЕНИЕ", t.glow, 0.0..=1.0, 0.01, Message::ThemeGlow),
        ]
        .spacing(10)
        .into()
    }

    fn post_section(&self) -> Element<'_, Message> {
        let p = &self.project.post;
        let mut c = column![
            slider_row("ЗЕРНО: СИЛА", p.grain, 0.0..=1.0, 0.01, Message::Grain),
            slider_row("ЗЕРНО: РАЗМЕР", p.grain_size, 0.0..=1.0, 0.01, Message::GrainSize),
            slider_row("ВИНЬЕТКА", p.vignette, 0.0..=1.0, 0.01, Message::Vignette),
            slider_row("ОРЕОЛ", p.bloom_strength, 0.0..=1.0, 0.01, Message::Bloom),
            slider_row("ОРЕОЛ: РАДИУС", p.bloom_radius, 0.0..=1.0, 0.01, Message::BloomRadius),
        ]
        .spacing(10);
        for slot in Slot::ZONES {
            c = c.push(slider_row(&format!("СВЕЧЕНИЕ: {}", slot.label()), p.slot_glow.get(slot), 0.0..=1.0, 0.01, move |v| Message::SlotGlow(slot, v)));
        }
        c.into()
    }

    fn export_section(&self) -> Element<'_, Message> {
        let e = &self.project.export;
        let res = [Resolution::Hd, Resolution::Uhd];
        let tl = self.project.timeline();
        let mut c = column![
            row![
                field("РАЗМЕР", ui::pick(res.map(|r| r.label()).to_vec(), Some(e.resolution.label()), |l| Message::ExportResolution(if l == "2160×3840" { Resolution::Uhd } else { Resolution::Hd }))),
                field("К/С", ui::pick(vec![30u32, 60], Some(e.fps), Message::ExportFps)),
                field("КОДЕК", ui::pick(vec!["h264".to_string(), "hevc".to_string()], Some(e.codec.clone()), Message::ExportCodec)),
            ]
            .spacing(6),
            row![ui::caption("ДЛИНА РОЛИКА"), Space::new().width(Length::Fill), ui::label(format!("{:.2} с", tl.total_duration()))],
        ]
        .spacing(10);
        if self.export.running {
            c = c.push(column![ui::progress(self.export.progress), row![ui::caption(&self.export.status), Space::new().width(Length::Fill), ui::quiet("ОТМЕНИТЬ").on_press(Message::CancelExport)].align_y(Alignment::Center)].spacing(6));
        } else {
            c = c.push(ui::accent("ЭКСПОРТ MP4").width(Length::Fill).on_press_maybe(self.analysis.as_ref().map(|_| Message::StartExport)));
            if !self.export.status.is_empty() {
                c = c.push(ui::caption(&self.export.status));
            }
            if self.export.last.is_some() {
                c = c.push(ui::quiet("[↗] ПОКАЗАТЬ В ПАПКЕ").on_press(Message::RevealExport));
            }
        }
        c.into()
    }

    fn mods_section(&self) -> Element<'_, Message> {
        let user: Vec<&CatalogEntry> = self.catalog.iter().filter(|e| !e.builtin).collect();
        let mut c = column![row![
            ui::ghost("[+] ДОБАВИТЬ").on_press(Message::InstallMod),
            ui::ghost("[↻] ОБНОВИТЬ").on_press(Message::ReloadMods),
            ui::ghost("[↗] ПАПКА").on_press(Message::RevealMods),
        ]
        .spacing(2)]
        .spacing(8);
        if self.status.ends_with("Заменить?") {
            c = c.push(row![ui::solid("ЗАМЕНИТЬ").on_press(Message::ConfirmReplace(true)), ui::ghost("НЕТ").on_press(Message::ConfirmReplace(false))].spacing(6));
        }
        if user.is_empty() && self.mod_problems.is_empty() {
            c = c.push(ui::caption("Модов пользователя нет"));
        }
        for e in user {
            c = c.push(row![ui::label(e.name.clone()), Space::new().width(Length::Fill), ui::caption(e.slot.label())]);
        }
        for p in &self.mod_problems {
            c = c.push(column![ui::label(p.folder.clone()), ui::error(p.error.clone())].spacing(2));
        }
        c.into()
    }

    // ---------- инспектор ----------

    fn right_panel(&self) -> Element<'_, Message> {
        let mut tabs = row![].spacing(4);
        for slot in Slot::ALL {
            tabs = tabs.push(ui::tab(slot.label(), slot == self.selected_slot).on_press(Message::SelectSlot(slot)));
        }
        let slot = self.selected_slot;
        let options: Vec<CatalogEntry> = self.catalog.iter().filter(|e| e.slot == slot && (!e.hidden || self.module_id(slot).as_deref() == Some(e.id.as_str()))).cloned().collect();
        let current = self.module_id(slot).and_then(|id| options.iter().find(|e| e.id == id).cloned());
        let mut c = column![
            container(ui::strong("ИНСПЕКТОР").size(ui::SMALL)).padding([6, 0]),
            tabs,
            field(
                "МОДУЛЬ",
                row![ui::pick(options, current.clone(), move |e| Message::SelectModule(slot, e)).placeholder("СЛОТ ПУСТ"), ui::icon("×").height(26).on_press(Message::ClearSlot(slot))]
                    .spacing(4)
                    .align_y(Alignment::Center)
            ),
        ]
        .spacing(10)
        .padding(iced::Padding { top: 4.0, bottom: 16.0, left: INSET, right: INSET });
        if let Some(e) = &current {
            if !e.description.is_empty() {
                c = c.push(ui::caption(e.description.clone()));
            }
        }
        if let Some(err) = self.scene_errors.get(&slot) {
            c = c.push(ui::error(format!("ОШИБКА: {err}")));
        }
        if let Some(id) = self.module_id(slot) {
            let values = self.project.modules.params(slot, &id);
            if let Some(e) = self.catalog.iter().find(|e| e.id == id) {
                c = c.push(ui::hline());
                c = c.push(self.params(&e.params, &values));
            }
            c = c.push(ui::quiet("[↺] СБРОСИТЬ ПАРАМЕТРЫ").on_press(Message::ResetParams));
        }
        ui::panel(ui::scroll(c), Edge::Left).width(RIGHT).into()
    }

    /// Контролы по схеме параметров мода.
    fn params<'a>(&'a self, schema: &'a Value, values: &serde_json::Map<String, Value>) -> Element<'a, Message> {
        let mut c: Column<'a, Message> = column![].spacing(12);
        let Some(obj) = schema.as_object() else { return c.into() };
        for (key, spec) in obj {
            let kind = spec["kind"].as_str().unwrap_or("");
            let name = spec["label"].as_str().unwrap_or(key).to_string();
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
                    field(name, ui::pick(opts, cur, move |x| Message::SetParam(k.clone(), Value::from(x))))
                }
                "color" => {
                    let s = value.as_str().unwrap_or("").to_string();
                    let swatch: Element<'a, Message> = match parse_hex(&s) {
                        Some(c) => ui::chip(c).width(26).height(26).into(),
                        None => Space::new().width(26).into(),
                    };
                    field(name, row![swatch, ui::input("#rrggbb", &s).on_input(move |x| Message::SetParam(k.clone(), Value::from(x)))].spacing(6).align_y(Alignment::Center))
                }
                "text" => field(name, ui::input("", value.as_str().unwrap_or("")).on_input(move |x| Message::SetParam(k.clone(), Value::from(x)))),
                "image" => {
                    let k2 = k.clone();
                    let has = value.as_str().is_some_and(|s| !s.is_empty());
                    field(
                        name,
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
        })
        .width(Length::Fill)
        .height(Length::Fill);
        let wave: Element<'_, Message> = Element::from(wave).map(Message::Wave);
        let repeats = matches!(tl.duration, DurationMode::Repeats { .. });
        let duration_input: Element<'_, Message> = match tl.duration {
            DurationMode::Repeats { repeats } => ui::input("1", &repeats.to_string()).on_input(Message::Repeats).width(56).into(),
            DurationMode::Seconds { seconds } => ui::input("15", &format!("{seconds}")).on_input(Message::Seconds).width(56).into(),
        };
        let controls = column![
            row![
                ui::solid(if self.playing() { "ПАУЗА" } else { "ПУСК" }).width(86).on_press_maybe(self.player.as_ref().map(|_| Message::PlayPause)),
                ui::ghost("СТОП").on_press_maybe(self.player.as_ref().map(|_| Message::Stop)),
                Space::new().width(10),
                text(format!("{:05.2}", self.time())).size(18).font(ui::UI_BOLD),
                text(format!("/ {:.2} с", tl.fragment_length())).size(ui::BASE).color(ui::MUTED),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            ui::caption(format!("ФРАГМЕНТ {:.2}–{:.2} с · {:.1} ТАКТА · ПРОБЕЛ — ПУСК И ПАУЗА", f.start_sec, f.end_sec, tl.fragment_bars())),
            row![
                ui::check("К ТАКТАМ", tl.snap_to_bars).on_toggle(Message::Snap),
                Space::new().width(6),
                ui::check("ПОВТОРЫ", repeats).on_toggle(Message::DurationRepeats),
                duration_input,
                ui::caption(if repeats { "РАЗ" } else { "СЕКУНД" }),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(10)
        .width(LEFT + 120.0);
        let wave_box = container(wave).padding(1).style(|_| iced::widget::container::Style {
            border: iced::Border { color: ui::LINE, width: 1.0, radius: 0.0.into() },
            background: Some(ui::PAPER_DEEP.into()),
            ..Default::default()
        });
        let body = row![controls, wave_box].spacing(INSET + 8.0).height(Length::Fill).align_y(Alignment::Center);
        ui::panel(container(body).padding(ui::pad(14.0, INSET)), Edge::Top).height(BOTTOM).width(Length::Fill).into()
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
