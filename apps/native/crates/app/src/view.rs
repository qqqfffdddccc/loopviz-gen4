//! Вид приложения: верхняя полоса проекта, левая панель настроек, превью, инспектор справа, транспорт с волной внизу.

use iced::widget::{
    button, canvas, checkbox, column, container, pick_list, rule, progress_bar, row, scrollable, shader, slider, text, text_input, Column, Space,
};
use iced::{Alignment, Color, Element, Length};
use loopviz_core::layout::{Slot, LAYOUT_PRESETS};
use loopviz_core::project::Resolution;
use loopviz_core::theme::{linear_to_srgb, THEME_PRESETS};
use loopviz_core::timeline::Duration as DurationMode;
use loopviz_mods::fonts::FAMILY_NAMES;
use serde_json::Value;

use crate::app::{App, Message, BOTTOM, LEFT, PAD, RIGHT, TOP};
use crate::catalog::CatalogEntry;
use crate::preview::Preview;
use crate::waveform::Waveform;

const SMALL: f32 = 12.0;

fn title(s: &str) -> Element<'_, Message> {
    column![Space::new().height(6), text(s).size(13), rule::horizontal(1)].spacing(4).into()
}

fn label(s: impl ToString) -> Element<'static, Message> {
    text(s.to_string()).size(SMALL).into()
}

/// Ползунок с подписью и значением.
fn slider_row<'a>(name: &str, value: f32, range: std::ops::RangeInclusive<f32>, step: f32, on: impl Fn(f32) -> Message + 'a) -> Element<'a, Message> {
    let digits = if step >= 1.0 { 0 } else if step >= 0.1 { 1 } else { 2 };
    column![
        row![text(name.to_string()).size(SMALL), Space::new().width(Length::Fill), text(format!("{value:.digits$}")).size(SMALL)],
        slider(range, value, on).step(step),
    ]
    .spacing(2)
    .into()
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
        let dirty = if self.dirty { "●" } else { "○" };
        let bar = row![
            text("LOOPVIZ").size(18),
            Space::new().width(16),
            text_input("Название проекта", &self.project.name).on_input(Message::Rename).width(260).size(14),
            text(dirty).size(14),
            Space::new().width(8),
            button(text("НОВЫЙ").size(SMALL)).on_press(Message::NewProject),
            button(text("ОТКРЫТЬ").size(SMALL)).on_press(Message::OpenProject),
            button(text("СОХРАНИТЬ").size(SMALL)).on_press(Message::SaveProject),
            button(text("СОХРАНИТЬ КАК").size(SMALL)).on_press(Message::SaveAs),
            pick_list(recent, None::<String>, Message::OpenRecent).placeholder("НЕДАВНИЕ").text_size(SMALL),
            Space::new().width(Length::Fill),
            text(&self.status).size(SMALL),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        container(bar).padding([8.0, PAD]).height(TOP).width(Length::Fill).into()
    }

    fn center(&self) -> Element<'_, Message> {
        let (pw, ph) = self.preview_size();
        let preview = shader(Preview { frame: self.frame.clone() }).width(pw as f32 / self.scale).height(ph as f32 / self.scale);
        container(column![preview, text(format!("Превью: {}", self.fps.text)).size(11).color(Color::from_rgb8(0x99, 0x99, 0x99))].spacing(4).align_x(Alignment::Center))
            .center(Length::Fill)
            .style(container::dark)
            .into()
    }

    // ---------- левая панель ----------

    fn left_panel(&self) -> Element<'_, Message> {
        let col = column![
            self.source_section(),
            self.layout_section(),
            self.theme_section(),
            self.post_section(),
            self.export_section(),
            self.mods_section(),
        ]
        .spacing(10)
        .padding([0.0, PAD]);
        container(scrollable(col).height(Length::Fill)).width(LEFT).into()
    }

    fn source_section(&self) -> Element<'_, Message> {
        let audio = self.project.media.audio.as_ref().map_or("аудио не загружено".to_string(), |m| m.name.clone());
        let midi = self.project.media.midi.as_ref().map_or("MIDI не загружен".to_string(), |m| m.name.clone());
        let mut c = column![
            title("ИСТОЧНИК"),
            row![button(text("[+] АУДИО").size(SMALL)).on_press(Message::OpenAudio), button(text("[+] MIDI").size(SMALL)).on_press(Message::OpenMidi)].spacing(8),
            label(audio),
            label(midi),
        ]
        .spacing(6);
        if let Some(m) = &self.midi_model {
            let sel = self.project.source.selected_tracks.clone();
            for t in &m.tracks {
                let on = sel.as_ref().is_none_or(|s| s.contains(&t.index));
                let idx = t.index;
                c = c.push(checkbox(on).label(format!("{} ({})", t.name, t.note_count)).text_size(SMALL).on_toggle(move |v| Message::ToggleTrack(idx, v)));
            }
        }
        let bpm_note = if self.project.source.bpm_from_midi { " (ИЗ MIDI)" } else if self.bpm_estimated { " (ОЦЕНКА)" } else { "" };
        c = c.push(
            row![
                column![label(format!("BPM{bpm_note}")), text_input("120", &format!("{}", self.project.source.bpm)).on_input(Message::Bpm).size(SMALL)].spacing(2),
                column![label("ДОЛЕЙ В ТАКТЕ"), text_input("4", &self.project.source.beats_per_bar.to_string()).on_input(Message::BeatsPerBar).size(SMALL)].spacing(2),
            ]
            .spacing(8),
        );
        c = c.push(slider_row("СМЕЩЕНИЕ MIDI, МС", self.project.source.midi_offset_ms, -500.0..=500.0, 1.0, Message::MidiOffset));
        c.into()
    }

    fn layout_section(&self) -> Element<'_, Message> {
        let layout = &self.project.layout.layout;
        let presets: Vec<String> = LAYOUT_PRESETS.iter().map(|p| p.name.to_string()).collect();
        let current = LAYOUT_PRESETS.iter().find(|p| layout.matches(p)).map(|p| p.name.to_string());
        let mut c = column![title("РАСКЛАДКА"), pick_list(presets, current, Message::LayoutPreset).placeholder("СВОЯ").text_size(SMALL)].spacing(6);
        for (i, zone) in layout.order.iter().enumerate() {
            let visible = !layout.hidden.contains(zone);
            let z = *zone;
            c = c.push(
                row![
                    checkbox(visible).label(zone.label()).text_size(SMALL).on_toggle(move |v| Message::ZoneVisible(z, v)),
                    Space::new().width(Length::Fill),
                    button(text("↑").size(SMALL)).on_press_maybe((i > 0).then_some(Message::ZoneMove(i, -1))),
                    button(text("↓").size(SMALL)).on_press_maybe((i < 2).then_some(Message::ZoneMove(i, 1))),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            );
        }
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
        let swatch = |c: [f32; 3]| container(Space::new().width(28).height(16)).style(move |_| container::Style::default().background(srgb(c)));
        column![
            title("ТЕМА"),
            pick_list(presets, current, Message::ThemePreset).placeholder("СВОЯ").text_size(SMALL),
            row![swatch(built.bg), swatch(built.ink), swatch(built.accent), swatch(built.accent_glow)].spacing(4),
            slider_row("АКЦЕНТ: СВЕТЛОТА", t.accent.l, 0.2..=0.95, 0.01, Message::AccentL),
            slider_row("АКЦЕНТ: НАСЫЩЕННОСТЬ", t.accent.c, 0.0..=0.3, 0.005, Message::AccentC),
            slider_row("АКЦЕНТ: ТОН", t.accent.h, 0.0..=360.0, 1.0, Message::AccentH),
            slider_row("БУМАГА", t.paper_tint, 0.0..=1.0, 0.01, Message::PaperTint),
            slider_row("СВЕЧЕНИЕ", t.glow, 0.0..=1.0, 0.01, Message::ThemeGlow),
        ]
        .spacing(6)
        .into()
    }

    fn post_section(&self) -> Element<'_, Message> {
        let p = &self.project.post;
        let mut c = column![
            title("ПОСТ"),
            slider_row("ЗЕРНО: СИЛА", p.grain, 0.0..=1.0, 0.01, Message::Grain),
            slider_row("ЗЕРНО: РАЗМЕР", p.grain_size, 0.0..=1.0, 0.01, Message::GrainSize),
            slider_row("ВИНЬЕТКА", p.vignette, 0.0..=1.0, 0.01, Message::Vignette),
            slider_row("ОРЕОЛ", p.bloom_strength, 0.0..=1.0, 0.01, Message::Bloom),
            slider_row("РАДИУС", p.bloom_radius, 0.0..=1.0, 0.01, Message::BloomRadius),
        ]
        .spacing(6);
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
            title("ЭКСПОРТ"),
            row![
                pick_list(res.map(|r| r.label()).to_vec(), Some(e.resolution.label()), |l| Message::ExportResolution(if l == "2160×3840" { Resolution::Uhd } else { Resolution::Hd })).text_size(SMALL),
                pick_list(vec![30u32, 60], Some(e.fps), Message::ExportFps).text_size(SMALL),
                pick_list(vec!["h264".to_string(), "hevc".to_string()], Some(e.codec.clone()), Message::ExportCodec).text_size(SMALL),
            ]
            .spacing(6),
            label(format!("Длина ролика {:.2} с", tl.total_duration())),
        ]
        .spacing(6);
        if self.export.running {
            c = c.push(progress_bar(0.0..=1.0, self.export.progress).girth(8));
            c = c.push(button(text("ОТМЕНИТЬ").size(SMALL)).on_press(Message::CancelExport));
        } else {
            c = c.push(button(text("[↓] ЭКСПОРТ MP4").size(SMALL)).on_press_maybe(self.analysis.as_ref().map(|_| Message::StartExport)));
        }
        if !self.export.status.is_empty() {
            c = c.push(label(&self.export.status));
        }
        if self.export.last.is_some() && !self.export.running {
            c = c.push(button(text("[↗] ПОКАЗАТЬ В ПАПКЕ").size(SMALL)).on_press(Message::RevealExport));
        }
        c.into()
    }

    fn mods_section(&self) -> Element<'_, Message> {
        let user: Vec<&CatalogEntry> = self.catalog.iter().filter(|e| !e.builtin).collect();
        let mut c = column![
            title("МОДЫ"),
            row![
                button(text("[+] ДОБАВИТЬ").size(SMALL)).on_press(Message::InstallMod),
                button(text("[↻] ПЕРЕЗАГРУЗИТЬ").size(SMALL)).on_press(Message::ReloadMods),
                button(text("[↗] ПАПКА").size(SMALL)).on_press(Message::RevealMods),
            ]
            .spacing(6),
        ]
        .spacing(6);
        if self.status.ends_with("Заменить?") {
            c = c.push(row![button(text("ЗАМЕНИТЬ").size(SMALL)).on_press(Message::ConfirmReplace(true)), button(text("НЕТ").size(SMALL)).on_press(Message::ConfirmReplace(false))].spacing(6));
        }
        if user.is_empty() && self.mod_problems.is_empty() {
            c = c.push(label("Модов пользователя нет"));
        }
        for e in user {
            c = c.push(label(format!("{} · {}", e.name, e.slot.label())));
        }
        for p in &self.mod_problems {
            c = c.push(text(format!("{}: {}", p.folder, p.error)).size(11).color(Color::from_rgb8(0xc0, 0x30, 0x30)));
        }
        c = c.push(Space::new().height(12));
        c.into()
    }

    // ---------- инспектор ----------

    fn right_panel(&self) -> Element<'_, Message> {
        let mut tabs = row![].spacing(4);
        for slot in Slot::ALL {
            let b = button(text(slot.label()).size(11)).on_press(Message::SelectSlot(slot));
            tabs = tabs.push(if slot == self.selected_slot { b.style(button::primary) } else { b.style(button::secondary) });
        }
        let slot = self.selected_slot;
        let options: Vec<CatalogEntry> = self.catalog.iter().filter(|e| e.slot == slot && (!e.hidden || self.module_id(slot).as_deref() == Some(e.id.as_str()))).cloned().collect();
        let current = self.module_id(slot).and_then(|id| options.iter().find(|e| e.id == id).cloned());
        let mut c = column![
            title("ИНСПЕКТОР"),
            tabs,
            row![pick_list(options, current.clone(), move |e| Message::SelectModule(slot, e)).placeholder("СЛОТ ПУСТ").text_size(SMALL), button(text("×").size(SMALL)).on_press(Message::ClearSlot(slot))].spacing(6),
        ]
        .spacing(8)
        .padding([0.0, PAD]);
        if let Some(e) = &current {
            if !e.description.is_empty() {
                c = c.push(text(e.description.clone()).size(11).color(Color::from_rgb8(0x77, 0x77, 0x77)));
            }
        }
        if let Some(err) = self.scene_errors.get(&slot) {
            c = c.push(text(format!("ОШИБКА: {err}")).size(11).color(Color::from_rgb8(0xc0, 0x30, 0x30)));
        }
        if let Some(id) = self.module_id(slot) {
            let values = self.project.modules.params(slot, &id);
            if let Some(e) = self.catalog.iter().find(|e| e.id == id) {
                c = c.push(self.params(&e.params, &values));
            }
            c = c.push(button(text("[↺] ПО УМОЛЧАНИЮ").size(SMALL)).on_press(Message::ResetParams));
        }
        container(scrollable(c).height(Length::Fill)).width(RIGHT).into()
    }

    /// Контролы по схеме параметров мода.
    fn params<'a>(&'a self, schema: &'a Value, values: &serde_json::Map<String, Value>) -> Element<'a, Message> {
        let mut c: Column<'a, Message> = column![].spacing(8);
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
                "toggle" => checkbox(value.as_bool().unwrap_or(false)).label(name).text_size(SMALL).on_toggle(move |x| Message::SetParam(k.clone(), Value::from(x))).into(),
                "select" | "font" => {
                    let opts: Vec<String> = if kind == "font" {
                        FAMILY_NAMES.iter().map(|s| s.to_string()).collect()
                    } else {
                        spec["options"].as_array().map(|a| a.iter().filter_map(|o| o.as_str().map(String::from)).collect()).unwrap_or_default()
                    };
                    let cur = value.as_str().map(String::from);
                    column![label(name), pick_list(opts, cur, move |x| Message::SetParam(k.clone(), Value::from(x))).text_size(SMALL)].spacing(2).into()
                }
                "text" | "color" => column![label(name), text_input("", value.as_str().unwrap_or("")).on_input(move |x| Message::SetParam(k.clone(), Value::from(x))).size(SMALL)].spacing(2).into(),
                "image" => {
                    let k2 = k.clone();
                    let has = value.as_str().is_some_and(|s| !s.is_empty());
                    column![
                        label(name),
                        row![
                            button(text("ВЫБРАТЬ").size(SMALL)).on_press(Message::PickImage(k.clone())),
                            button(text("УБРАТЬ").size(SMALL)).on_press_maybe(has.then(|| Message::SetParam(k2, Value::from("")))),
                        ]
                        .spacing(6)
                    ]
                    .spacing(2)
                    .into()
                }
                _ => label(format!("{name}: вид «{kind}» не поддержан")),
            };
            c = c.push(ctl);
        }
        c.into()
    }

    // ---------- транспорт ----------

    fn transport(&self) -> Element<'_, Message> {
        let tl = self.project.timeline();
        let f = self.project.timeline.fragment;
        let theme = self.project.theme.build();
        let wave = canvas(Waveform {
            peaks: self.peaks.clone(),
            duration: self.analysis.as_ref().map_or(0.0, |a| a.duration),
            fragment: (f.start_sec, f.end_sec),
            playhead: f.start_sec + self.time(),
            accent: srgb(theme.accent),
            ink: Color::from_rgb8(0xdd, 0xdd, 0xdd),
        })
        .width(Length::Fill)
        .height(Length::Fill);
        let wave: Element<'_, Message> = Element::from(wave).map(Message::Wave);
        let repeats = matches!(tl.duration, DurationMode::Repeats { .. });
        let duration_input: Element<'_, Message> = match tl.duration {
            DurationMode::Repeats { repeats } => text_input("1", &repeats.to_string()).on_input(Message::Repeats).width(60).size(SMALL).into(),
            DurationMode::Seconds { seconds } => text_input("15", &format!("{seconds}")).on_input(Message::Seconds).width(60).size(SMALL).into(),
        };
        let controls = column![
            row![
                button(text(if self.playing() { "[❚❚] ПАУЗА" } else { "[▶] ПУСК" }).size(SMALL)).on_press_maybe(self.player.as_ref().map(|_| Message::PlayPause)),
                button(text("[■] СТОП").size(SMALL)).on_press_maybe(self.player.as_ref().map(|_| Message::Stop)),
            ]
            .spacing(6),
            label(format!("{:5.2} / {:.2} с · фрагмент {:.2}–{:.2} с · {:.1} такта", self.time(), tl.fragment_length(), f.start_sec, f.end_sec, tl.fragment_bars())),
            row![
                checkbox(tl.snap_to_bars).label("ПРИЛИПАНИЕ К ТАКТАМ").text_size(SMALL).on_toggle(Message::Snap),
                checkbox(repeats).label("ПОВТОРЫ").text_size(SMALL).on_toggle(Message::DurationRepeats),
                duration_input,
                label(if repeats { "раз" } else { "секунд" }),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(6)
        .width(560);
        container(row![controls, wave].spacing(PAD).height(Length::Fill)).padding(PAD).height(BOTTOM).width(Length::Fill).into()
    }
}
