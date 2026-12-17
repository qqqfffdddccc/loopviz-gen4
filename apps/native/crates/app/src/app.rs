//! Состояние и логика приложения. Источник правды — проект (`Project`); сцена для рендера собирается из него.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use iced::{keyboard, window, Size, Subscription, Task};
use loopviz_core::analysis::{self, Analysis};
use loopviz_core::audio::{self, Clip};
use loopviz_core::layout::{Slot, LAYOUT_PRESETS};
use loopviz_core::midi::{self, MidiModel, MidiQuery};
use loopviz_core::project::{self, data_dir, MediaRef, Project};
use loopviz_core::theme::THEME_PRESETS;
use loopviz_core::timeline::Duration as DurationMode;
use loopviz_mods::fonts::Fonts;
use loopviz_render::export::{self, Codec, ExportConfig, ExportEvent};
use loopviz_render::frame::FrameDraw;
use loopviz_render::scene::{SceneBuilder, SceneSpec, SlotModule};

use crate::catalog::{self, CatalogEntry, ModProblem};
use crate::player::Player;
use crate::preview;
use crate::waveform::WaveMessage;
use crate::worker::{self, Reply, Request, SceneWorker};

pub const ASPECT: f32 = 9.0 / 16.0;
pub const LEFT: f32 = 320.0;
pub const RIGHT: f32 = 300.0;
pub const TOP: f32 = 48.0;
pub const BOTTOM: f32 = 132.0;
/// Поля сцены вокруг превью и строка FPS под ним.
pub const STAGE_PAD: f32 = 24.0;
pub const STAGE_CAPTION: f32 = 24.0;

pub struct LoadedAudio {
    pub media: MediaRef,
    pub clip: Clip,
    pub analysis: Analysis,
    pub took: Duration,
    /// Восстановление проекта: фрагмент и темп не трогать.
    pub restoring: bool,
}

#[derive(Clone)]
pub enum Message {
    // проект
    NewProject,
    OpenProject,
    OpenPicked(Option<PathBuf>),
    SaveProject,
    SaveAs,
    SavePicked(Option<PathBuf>),
    Rename(String),
    OpenRecent(String),
    OpenRecentPath(PathBuf),
    // источник
    OpenAudio,
    OpenMidi,
    AudioPicked(Option<PathBuf>),
    MidiPicked(Option<PathBuf>),
    AudioLoaded(Arc<Result<LoadedAudio, String>>),
    ToggleTrack(u16, bool),
    Bpm(String),
    BeatsPerBar(String),
    MidiOffset(f32),
    // транспорт
    PlayPause,
    Stop,
    Wave(WaveMessage),
    Snap(bool),
    Repeats(String),
    Seconds(String),
    DurationRepeats(bool),
    // модули
    SelectSlot(Slot),
    SelectModule(Slot, CatalogEntry),
    ClearSlot(Slot),
    SetParam(String, serde_json::Value),
    PickImage(String),
    ImagePicked(String, Option<PathBuf>),
    ResetParams,
    // раскладка
    LayoutPreset(String),
    ZoneVisible(Slot, bool),
    ZoneMove(usize, isize),
    Split(Slot, Slot, f32),
    Gap(f32),
    Feather(f32),
    // тема и пост
    ThemePreset(String),
    AccentL(f32),
    AccentC(f32),
    AccentH(f32),
    PaperTint(f32),
    ThemeGlow(f32),
    Grain(f32),
    GrainSize(f32),
    Vignette(f32),
    Bloom(f32),
    BloomRadius(f32),
    SlotGlow(Slot, f32),
    // экспорт
    ExportResolution(project::Resolution),
    ExportFps(u32),
    ExportCodec(String),
    StartExport,
    ExportPathPicked(Option<PathBuf>),
    CancelExport,
    RevealExport,
    // моды
    InstallMod,
    ModFolderPicked(Option<PathBuf>),
    ConfirmReplace(bool),
    ReloadMods,
    RevealMods,
    // служебное
    ToggleSection(&'static str),
    TakeScreenshot,
    Screenshot(window::Screenshot),
    SceneReady(Arc<Reply>),
    Tick,
    Poll,
    Window(window::Event),
    ScaleFactor(f32),
    Key(keyboard::Key),
    Quit,
}

impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Message")
    }
}

pub struct ExportState {
    pub running: bool,
    pub cancel: Arc<AtomicBool>,
    pub rx: Option<mpsc::Receiver<ExportEvent>>,
    pub progress: f32,
    pub status: String,
    pub last: Option<PathBuf>,
}

pub struct Fps {
    pub since: Instant,
    pub rendered_at: u64,
    pub built: u32,
    pub build_ms: f64,
    pub text: String,
}

impl Fps {
    pub fn new() -> Fps {
        Fps { since: Instant::now(), rendered_at: preview::RENDERED.load(Ordering::Relaxed), built: 0, build_ms: 0.0, text: "—".into() }
    }
}

pub struct App {
    pub project: Project,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    autosave_due: Option<Instant>,
    pub recent: Vec<PathBuf>,
    pub catalog: Vec<CatalogEntry>,
    pub mod_problems: Vec<ModProblem>,
    pending_replace: Option<PathBuf>,
    /// Хост для чтения модов в каталог (в потоке интерфейса, только при загрузке каталога).
    inspector: SceneBuilder,
    worker: SceneWorker,
    scene_busy: bool,
    scene_pending: bool,
    pub scene_errors: HashMap<Slot, String>,
    pub spec: SceneSpec,
    pub clip: Option<Arc<Clip>>,
    pub analysis: Option<Arc<Analysis>>,
    pub peaks: Option<Arc<Vec<f32>>>,
    pub midi_model: Option<MidiModel>,
    pub player: Option<Player>,
    pub bpm_estimated: bool,
    pub selected_slot: Slot,
    pub export: ExportState,
    pub frame: Option<Arc<FrameDraw>>,
    pub window: Size,
    pub scale: f32,
    pub fps: Fps,
    pub status: String,
    /// Свёрнутые разделы левой панели.
    pub collapsed: HashSet<&'static str>,
    /// Позиция для превью без звука (перемотка на паузе).
    paused_t: f32,
}

fn default_module(slot: Slot) -> &'static str {
    match slot {
        Slot::Hero => "builtin.hero.sky-collage",
        Slot::Midi => "builtin.midi.roll",
        Slot::Wave => "builtin.wave.mirror",
        Slot::Overlay => "builtin.overlay.text",
    }
}

fn recent_file() -> PathBuf {
    data_dir().join("recent.json")
}

fn autosave_file() -> PathBuf {
    data_dir().join("autosave.loopviz")
}

impl App {
    pub fn boot() -> (App, Task<Message>) {
        let fonts = Arc::new(Fonts::builtin());
        let mut inspector = SceneBuilder::new(fonts.clone()).expect("хост модов");
        let (catalog, mod_problems) = catalog::load(&mut inspector);
        let worker = SceneWorker::spawn(fonts);
        let recent: Vec<PathBuf> = std::fs::read_to_string(recent_file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let mut app = App {
            project: Project::default(),
            path: None,
            dirty: false,
            autosave_due: None,
            recent,
            catalog,
            mod_problems,
            pending_replace: None,
            inspector,
            worker,
            scene_busy: false,
            scene_pending: false,
            scene_errors: HashMap::new(),
            spec: SceneSpec::default(),
            clip: None,
            analysis: None,
            peaks: None,
            midi_model: None,
            player: None,
            bpm_estimated: false,
            selected_slot: Slot::Hero,
            export: ExportState { running: false, cancel: Arc::new(AtomicBool::new(false)), rx: None, progress: 0.0, status: String::new(), last: None },
            frame: None,
            window: Size::new(1400.0, 900.0),
            scale: 1.0,
            fps: Fps::new(),
            status: "Перетащите в окно WAV, MP3, FLAC или MIDI".into(),
            collapsed: HashSet::new(),
            paused_t: 0.0,
        };
        let mut tasks = vec![window::oldest().and_then(window::scale_factor).map(Message::ScaleFactor)];
        // Снимок окна для проверок оформления: LOOPVIZ_SCREENSHOT=файл.png, LOOPVIZ_SCREENSHOT_AT=секунд.
        if let Ok(list) = std::env::var("LOOPVIZ_COLLAPSED") {
            app.collapsed = crate::view::SECTIONS.iter().copied().filter(|s| list.split(',').any(|x| x.trim() == *s)).collect();
        }
        if std::env::var_os("LOOPVIZ_SCREENSHOT").is_some() {
            let at = std::env::var("LOOPVIZ_SCREENSHOT_AT").ok().and_then(|s| s.parse::<f32>().ok()).unwrap_or(4.0);
            tasks.push(Task::perform(tokio::time::sleep(Duration::from_secs_f32(at)), |_| Message::TakeScreenshot));
        }
        if let Some(secs) = std::env::var("LOOPVIZ_QUIT_AFTER").ok().and_then(|s| s.parse::<u64>().ok()) {
            tasks.push(Task::perform(tokio::time::sleep(Duration::from_secs(secs)), |_| Message::Quit));
        }
        let args: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
        if args.is_empty() {
            // Без аргументов — восстановление последнего сеанса.
            if let Ok(p) = Project::load(&autosave_file()) {
                tasks.push(app.adopt(p, None));
            }
        }
        for a in args {
            tasks.push(Task::done(file_message(a)));
        }
        app.sync();
        (app, Task::batch(tasks))
    }

    // ---------- производные данные ----------

    pub fn module_id(&self, slot: Slot) -> Option<String> {
        match self.project.modules.selected.get(slot.id()) {
            Some(v) => v.clone(),
            None => Some(default_module(slot).to_string()),
        }
    }

    pub fn entry(&self, id: &str) -> Option<&CatalogEntry> {
        self.catalog.iter().find(|e| e.id == id)
    }

    /// Сцена из проекта: вызывается после каждого изменения.
    pub fn sync(&mut self) {
        let mut modules = HashMap::new();
        for slot in Slot::ALL {
            if let Some(id) = self.module_id(slot) {
                if let Some(e) = self.entry(&id) {
                    modules.insert(slot, SlotModule { id: id.clone(), source: e.source.clone(), params: self.project.modules.params(slot, &id) });
                }
            }
        }
        let midi = self.midi_model.as_ref().map(|m| {
            let mut m = m.clone();
            if let Some(sel) = &self.project.source.selected_tracks {
                for t in &mut m.tracks {
                    t.selected = sel.contains(&t.index);
                }
            }
            Arc::new(MidiQuery::new(&m, self.project.source.midi_offset_ms / 1000.0))
        });
        self.spec = SceneSpec {
            timeline: self.project.timeline(),
            layout: self.project.layout.layout.clone(),
            gap: self.project.layout.gap,
            feather: self.project.layout.feather,
            theme: self.project.theme,
            post: self.project.post,
            modules,
            analysis: self.analysis.clone(),
            midi,
        };
        if let Some(p) = &self.player {
            let f = self.project.timeline.fragment;
            p.set_fragment(f.start_sec, f.end_sec);
        }
    }

    fn changed(&mut self) {
        self.dirty = true;
        self.autosave_due = Some(Instant::now() + Duration::from_secs(2));
        self.sync();
    }

    pub fn preview_size(&self) -> (u32, u32) {
        let w = (self.window.width - LEFT - RIGHT - STAGE_PAD * 2.0).max(90.0);
        let h = (self.window.height - TOP - BOTTOM - STAGE_PAD * 2.0 - STAGE_CAPTION).max(160.0);
        let h = h.min(w / ASPECT);
        let w = h * ASPECT;
        (((w * self.scale).round() as u32).max(2), ((h * self.scale).round() as u32).max(2))
    }

    /// Время ролика внутри фрагмента.
    pub fn time(&self) -> f32 {
        // Перемотка на паузе сдвигает позицию плеера, поэтому она и есть время превью.
        self.player.as_ref().map_or(self.paused_t, |p| p.position())
    }

    pub fn playing(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.is_playing())
    }

    /// Просит у потока сцены новый кадр; пока предыдущий не готов, запрос откладывается.
    fn rebuild(&mut self) {
        if self.scene_busy {
            self.scene_pending = true;
            return;
        }
        let (w, h) = self.preview_size();
        self.worker.request(Request { spec: self.spec.clone(), t: self.time(), w, h });
        self.scene_busy = true;
        self.scene_pending = false;
    }

    // ---------- проект ----------

    /// Принимает загруженный проект: медиа подгружаются из кеша.
    fn adopt(&mut self, p: Project, path: Option<PathBuf>) -> Task<Message> {
        self.project = p;
        self.path = path;
        self.dirty = false;
        self.clip = None;
        self.analysis = None;
        self.peaks = None;
        self.player = None;
        self.midi_model = None;
        let mut tasks = Vec::new();
        if let Some(m) = self.project.media.midi.clone() {
            match midi::load(&project::media_path(&m)) {
                Ok(model) => self.midi_model = Some(model),
                Err(e) => self.status = format!("MIDI проекта не найден ({}): {e}", m.name),
            }
        }
        if let Some(a) = self.project.media.audio.clone() {
            let path = project::media_path(&a);
            tasks.push(Task::perform(
                async move { tokio::task::spawn_blocking(move || load_audio(&path, a, true)).await.unwrap_or_else(|e| Err(e.to_string())) },
                |r| Message::AudioLoaded(Arc::new(r)),
            ));
        }
        self.sync();
        Task::batch(tasks)
    }

    fn remember(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(8);
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::write(recent_file(), serde_json::to_string(&self.recent).unwrap_or_default());
    }

    fn save_to(&mut self, path: PathBuf) {
        let path = if path.extension().is_some() { path } else { path.with_extension(project::EXTENSION) };
        match self.project.save(&path) {
            Ok(()) => {
                self.dirty = false;
                self.status = format!("Сохранено: {}", path.display());
                self.remember(&path);
                self.path = Some(path);
            }
            Err(e) => self.status = format!("Не сохранено: {e}"),
        }
    }

    fn autosave(&mut self) {
        if self.autosave_due.is_some_and(|t| Instant::now() >= t) {
            self.autosave_due = None;
            let _ = std::fs::create_dir_all(data_dir());
            if let Err(e) = self.project.save(&autosave_file()) {
                eprintln!("[autosave] {e}");
            }
        }
    }

    // ---------- источник ----------

    fn set_audio(&mut self, loaded: LoadedAudio) {
        let a = &loaded.analysis;
        self.status = format!("{} · {:.2} с · разбор {:.0} мс", loaded.media.name, a.duration, loaded.took.as_secs_f64() * 1000.0);
        if !loaded.restoring {
            self.project.media.audio = Some(loaded.media.clone());
            if !self.project.source.bpm_from_midi {
                self.project.source.bpm = (a.bpm * 10.0).round() / 10.0;
                self.bpm_estimated = true;
            }
            let tl = self.project.timeline().with_fragment(0.0, a.duration, a.duration);
            self.project.timeline.fragment = tl.fragment;
            self.dirty = true;
            self.autosave_due = Some(Instant::now());
        }
        self.peaks = Some(Arc::new(a.peaks.clone()));
        match Player::new(&loaded.clip) {
            Ok(p) => {
                if std::env::var("LOOPVIZ_AUTOPLAY").as_deref() == Ok("1") {
                    p.play();
                }
                self.player = Some(p);
            }
            Err(e) => self.status = format!("Нет звука: {e}"),
        }
        self.analysis = Some(Arc::new(loaded.analysis));
        self.clip = Some(Arc::new(loaded.clip));
        self.sync();
    }

    fn set_midi(&mut self, path: &Path) {
        let result = project::store_media(path).and_then(|(r, cached)| midi::load(&cached).map(|m| (r, m)));
        match result {
            Ok((r, model)) => {
                self.status = format!("{} · нот {} · дорожек {}", r.name, model.notes.len(), model.tracks.len());
                if let Some(tempo) = model.tempo {
                    self.project.source.bpm = tempo;
                    self.project.source.bpm_from_midi = true;
                    self.bpm_estimated = false;
                }
                if let Some((n, _)) = model.time_signature {
                    self.project.source.beats_per_bar = n as u32;
                }
                self.project.source.selected_tracks = None;
                self.project.media.midi = Some(r);
                self.midi_model = Some(model);
                if let Some(a) = &self.analysis {
                    let d = a.duration;
                    let f = self.project.timeline.fragment;
                    self.project.timeline.fragment = self.project.timeline().with_fragment(f.start_sec, f.end_sec, d).fragment;
                }
                self.changed();
            }
            Err(e) => self.status = format!("Ошибка MIDI: {e}"),
        }
    }

    // ---------- обновление ----------

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let mut task = Task::none();
        match message {
            Message::NewProject => {
                task = self.adopt(Project::default(), None);
                self.dirty = false;
                self.status = "Новый проект".into();
            }
            Message::OpenProject => {
                return Task::perform(
                    async { rfd::AsyncFileDialog::new().add_filter("Проект LoopViz", &[project::EXTENSION]).pick_file().await.map(|f| f.path().to_path_buf()) },
                    Message::OpenPicked,
                )
            }
            Message::OpenPicked(Some(path)) | Message::OpenRecentPath(path) => match Project::load(&path) {
                Ok(p) => {
                    self.remember(&path);
                    self.status = format!("Открыт: {}", path.display());
                    task = self.adopt(p, Some(path));
                }
                Err(e) => self.status = e,
            },
            Message::OpenRecent(name) => {
                if let Some(p) = self.recent.iter().find(|p| p.display().to_string() == name).cloned() {
                    return self.update(Message::OpenRecentPath(p));
                }
            }
            Message::SaveProject => match self.path.clone() {
                Some(p) => self.save_to(p),
                None => return self.update(Message::SaveAs),
            },
            Message::SaveAs => {
                let name = format!("{}.{}", self.project.name, project::EXTENSION);
                return Task::perform(
                    async move { rfd::AsyncFileDialog::new().set_file_name(&name).add_filter("Проект LoopViz", &[project::EXTENSION]).save_file().await.map(|f| f.path().to_path_buf()) },
                    Message::SavePicked,
                );
            }
            Message::SavePicked(Some(p)) => self.save_to(p),
            Message::Rename(name) => {
                self.project.name = name;
                self.changed();
            }
            Message::OpenAudio => {
                return Task::perform(
                    async { rfd::AsyncFileDialog::new().add_filter("Аудио", &["wav", "mp3", "flac", "ogg", "aif", "aiff"]).pick_file().await.map(|f| f.path().to_path_buf()) },
                    Message::AudioPicked,
                )
            }
            Message::OpenMidi => {
                return Task::perform(
                    async { rfd::AsyncFileDialog::new().add_filter("MIDI", &["mid", "midi"]).pick_file().await.map(|f| f.path().to_path_buf()) },
                    Message::MidiPicked,
                )
            }
            Message::AudioPicked(Some(path)) => {
                self.status = format!("Разбор {}…", path.display());
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let (r, cached) = project::store_media(&path)?;
                            load_audio(&cached, r, false)
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    |r| Message::AudioLoaded(Arc::new(r)),
                );
            }
            Message::AudioLoaded(result) => match Arc::try_unwrap(result) {
                Ok(Ok(loaded)) => self.set_audio(loaded),
                Ok(Err(e)) => self.status = format!("Ошибка аудио: {e}"),
                Err(_) => {}
            },
            Message::MidiPicked(Some(path)) => self.set_midi(&path),
            Message::AudioPicked(None) | Message::MidiPicked(None) | Message::OpenPicked(None) | Message::SavePicked(None) | Message::ExportPathPicked(None) | Message::ModFolderPicked(None) => {}
            Message::ToggleTrack(index, on) => {
                let all: Vec<u16> = self.midi_model.as_ref().map(|m| m.tracks.iter().map(|t| t.index).collect()).unwrap_or_default();
                let mut sel = self.project.source.selected_tracks.clone().unwrap_or(all);
                sel.retain(|t| *t != index);
                if on {
                    sel.push(index);
                }
                sel.sort();
                self.project.source.selected_tracks = Some(sel);
                self.changed();
            }
            Message::Bpm(s) => {
                if let Ok(v) = s.replace(',', ".").parse::<f32>() {
                    if (20.0..=400.0).contains(&v) {
                        self.project.source.bpm = v;
                        self.project.source.bpm_from_midi = false;
                        self.bpm_estimated = false;
                        self.refit();
                        self.changed();
                    }
                }
            }
            Message::BeatsPerBar(s) => {
                if let Ok(v) = s.parse::<u32>() {
                    if (1..=16).contains(&v) {
                        self.project.source.beats_per_bar = v;
                        self.refit();
                        self.changed();
                    }
                }
            }
            Message::MidiOffset(ms) => {
                self.project.source.midi_offset_ms = ms;
                self.changed();
            }
            Message::PlayPause => {
                if let Some(p) = &self.player {
                    if p.is_playing() {
                        p.pause()
                    } else {
                        p.play();
                        self.fps = Fps::new();
                    }
                }
            }
            Message::Stop => {
                if let Some(p) = &self.player {
                    p.stop();
                }
                self.paused_t = 0.0;
            }
            Message::Wave(WaveMessage::Select(a, b)) => {
                if let Some(an) = &self.analysis {
                    let tl = self.project.timeline().with_fragment(a, b, an.duration);
                    self.project.timeline.fragment = tl.fragment;
                    self.changed();
                }
            }
            Message::Wave(WaveMessage::Seek(t)) => {
                let f = self.project.timeline.fragment;
                let local = (t - f.start_sec).clamp(0.0, (f.end_sec - f.start_sec).max(0.0));
                if let Some(p) = &self.player {
                    p.seek(local);
                }
                self.paused_t = local;
            }
            Message::Snap(on) => {
                self.project.timeline.snap = on;
                self.refit();
                self.changed();
            }
            Message::Repeats(s) => {
                if let Ok(n) = s.parse::<u32>() {
                    self.project.timeline.duration = DurationMode::Repeats { repeats: n.clamp(1, 999) };
                    self.changed();
                }
            }
            Message::Seconds(s) => {
                if let Ok(v) = s.replace(',', ".").parse::<f32>() {
                    self.project.timeline.duration = DurationMode::Seconds { seconds: v.clamp(0.5, 3600.0) };
                    self.changed();
                }
            }
            Message::DurationRepeats(on) => {
                let tl = self.project.timeline();
                self.project.timeline.duration = if on {
                    DurationMode::Repeats { repeats: (tl.total_duration() / tl.fragment_length().max(0.01)).round().max(1.0) as u32 }
                } else {
                    DurationMode::Seconds { seconds: (tl.total_duration() * 10.0).round() / 10.0 }
                };
                self.changed();
            }
            Message::SelectSlot(s) => self.selected_slot = s,
            Message::SelectModule(slot, e) => {
                self.project.modules.select(slot, Some(e.id));
                self.selected_slot = slot;
                self.changed();
            }
            Message::ClearSlot(slot) => {
                self.project.modules.select(slot, None);
                self.changed();
            }
            Message::SetParam(key, value) => {
                if let Some(id) = self.module_id(self.selected_slot) {
                    self.project.modules.set_param(self.selected_slot, &id, &key, value);
                    self.changed();
                }
            }
            Message::PickImage(key) => {
                return Task::perform(
                    async { rfd::AsyncFileDialog::new().add_filter("Изображение", &["png", "jpg", "jpeg", "webp"]).pick_file().await.map(|f| f.path().to_path_buf()) },
                    move |p| Message::ImagePicked(key.clone(), p),
                )
            }
            Message::ImagePicked(key, Some(path)) => match project::store_media(&path) {
                Ok((r, _)) => return self.update(Message::SetParam(key, serde_json::json!(format!("media:{}.{}", r.hash, r.ext)))),
                Err(e) => self.status = e,
            },
            Message::ImagePicked(_, None) => {}
            Message::ResetParams => {
                if let Some(id) = self.module_id(self.selected_slot) {
                    self.project.modules.reset_params(self.selected_slot, &id);
                    self.changed();
                }
            }
            Message::LayoutPreset(name) => {
                if let Some(p) = LAYOUT_PRESETS.iter().find(|p| p.name == name) {
                    self.project.layout.layout = p.layout();
                    self.changed();
                }
            }
            Message::ZoneVisible(zone, on) => {
                self.project.layout.layout = self.project.layout.layout.with_hidden(zone, !on);
                self.changed();
            }
            Message::ZoneMove(from, delta) => {
                let to = (from as isize + delta).clamp(0, 2) as usize;
                self.project.layout.layout = self.project.layout.layout.move_zone(from, to);
                self.changed();
            }
            Message::Split(a, b, share) => {
                self.project.layout.layout = self.project.layout.layout.with_split(a, b, share);
                self.changed();
            }
            Message::Gap(v) => {
                self.project.layout.gap = v;
                self.changed();
            }
            Message::Feather(v) => {
                self.project.layout.feather = v;
                self.changed();
            }
            Message::ThemePreset(name) => {
                if let Some(p) = THEME_PRESETS.iter().find(|p| p.name == name) {
                    self.project.theme = p.settings;
                    self.changed();
                }
            }
            Message::AccentL(v) => {
                self.project.theme.accent.l = v;
                self.changed();
            }
            Message::AccentC(v) => {
                self.project.theme.accent.c = v;
                self.changed();
            }
            Message::AccentH(v) => {
                self.project.theme.accent.h = v;
                self.changed();
            }
            Message::PaperTint(v) => {
                self.project.theme.paper_tint = v;
                self.changed();
            }
            Message::ThemeGlow(v) => {
                self.project.theme.glow = v;
                self.changed();
            }
            Message::Grain(v) => {
                self.project.post.grain = v;
                self.changed();
            }
            Message::GrainSize(v) => {
                self.project.post.grain_size = v;
                self.changed();
            }
            Message::Vignette(v) => {
                self.project.post.vignette = v;
                self.changed();
            }
            Message::Bloom(v) => {
                self.project.post.bloom_strength = v;
                self.changed();
            }
            Message::BloomRadius(v) => {
                self.project.post.bloom_radius = v;
                self.changed();
            }
            Message::SlotGlow(slot, v) => {
                self.project.post.slot_glow.set(slot, v);
                self.changed();
            }
            Message::ExportResolution(r) => {
                self.project.export.resolution = r;
                self.changed();
            }
            Message::ExportFps(f) => {
                self.project.export.fps = f;
                self.changed();
            }
            Message::ExportCodec(c) => {
                self.project.export.codec = c;
                self.changed();
            }
            Message::StartExport => {
                if self.export.running {
                    return Task::none();
                }
                let name = format!("{}_{}_{}.mp4", self.project.name.replace(['/', '\\'], "_"), if self.project.export.resolution == project::Resolution::Uhd { "4k" } else { "1080p" }, self.project.export.fps);
                return Task::perform(
                    async move { rfd::AsyncFileDialog::new().set_file_name(&name).add_filter("MP4", &["mp4"]).save_file().await.map(|f| f.path().to_path_buf()) },
                    Message::ExportPathPicked,
                );
            }
            Message::ExportPathPicked(Some(path)) => {
                let (w, h) = self.project.export.resolution.size();
                let (tx, rx) = mpsc::channel();
                self.export.cancel = Arc::new(AtomicBool::new(false));
                let config = ExportConfig {
                    spec: self.spec.clone(),
                    clip: self.clip.clone(),
                    width: w,
                    height: h,
                    fps: self.project.export.fps,
                    codec: if self.project.export.codec == "hevc" { Codec::Hevc } else { Codec::H264 },
                    output: path,
                };
                export::spawn(config, tx, self.export.cancel.clone());
                self.export.rx = Some(rx);
                self.export.running = true;
                self.export.progress = 0.0;
                self.export.status = "Подготовка…".into();
            }
            Message::CancelExport => self.export.cancel.store(true, Ordering::Relaxed),
            Message::RevealExport => {
                if let Some(dir) = self.export.last.as_ref().and_then(|p| p.parent()) {
                    catalog::reveal(dir);
                }
            }
            Message::InstallMod => {
                return Task::perform(async { rfd::AsyncFileDialog::new().set_title("Папка мода с manifest.json").pick_folder().await.map(|f| f.path().to_path_buf()) }, Message::ModFolderPicked)
            }
            Message::ModFolderPicked(Some(dir)) => match catalog::install(&dir, false) {
                Ok(id) => {
                    self.status = format!("Мод «{id}» установлен");
                    return self.update(Message::ReloadMods);
                }
                Err(e) if e.starts_with("EXISTS:") => {
                    self.status = format!("Мод «{}» уже установлен. Заменить?", &e[7..]);
                    self.pending_replace = Some(dir);
                }
                Err(e) => self.status = format!("Мод не установлен: {e}"),
            },
            Message::ConfirmReplace(yes) => {
                if let Some(dir) = self.pending_replace.take() {
                    if yes {
                        match catalog::install(&dir, true) {
                            Ok(id) => {
                                self.status = format!("Мод «{id}» заменён");
                                return self.update(Message::ReloadMods);
                            }
                            Err(e) => self.status = format!("Мод не установлен: {e}"),
                        }
                    } else {
                        self.status = "Установка отменена".into();
                    }
                }
            }
            Message::ReloadMods => {
                let (c, p) = catalog::load(&mut self.inspector);
                self.catalog = c;
                self.mod_problems = p;
                // Слоты с модами пользователя перечитываются: источник мог измениться.
                self.sync();
            }
            Message::RevealMods => catalog::reveal(&catalog::mods_dir()),
            Message::TakeScreenshot => return window::oldest().and_then(window::screenshot).map(Message::Screenshot),
            Message::Screenshot(shot) => {
                if let Some(path) = std::env::var_os("LOOPVIZ_SCREENSHOT") {
                    let path = PathBuf::from(path);
                    match crate::cli::write_png(&path, &shot.rgba, shot.size.width, shot.size.height) {
                        Ok(()) => println!("[screenshot] {}", path.display()),
                        Err(e) => eprintln!("[screenshot] {e}"),
                    }
                }
            }
            Message::ToggleSection(name) => {
                if !self.collapsed.remove(name) {
                    self.collapsed.insert(name);
                }
            }
            Message::SceneReady(reply) => {
                self.frame = Some(reply.frame.clone());
                self.scene_errors = reply.errors.clone();
                self.fps.build_ms += reply.build_ms;
                self.fps.built += 1;
                self.scene_busy = false;
                // Кадр показан; если за это время что-то менялось, нужен следующий.
                if !self.scene_pending && !self.playing() {
                    return Task::none();
                }
                if !self.playing() {
                    self.rebuild();
                    return Task::none();
                }
                // При воспроизведении следующий кадр запрашивает тик.
                if self.scene_pending {
                    self.rebuild();
                }
                return Task::none();
            }
            Message::Tick => self.report_fps(),
            Message::Poll => {
                self.poll_export();
                self.autosave();
            }
            Message::Window(window::Event::Resized(size)) => self.window = size,
            Message::Window(window::Event::Rescaled(s)) => self.scale = s,
            Message::Window(window::Event::FileDropped(path)) => return self.update(file_message(path)),
            Message::Window(_) => {}
            Message::ScaleFactor(s) => self.scale = s,
            Message::Key(keyboard::Key::Named(keyboard::key::Named::Space)) => return self.update(Message::PlayPause),
            Message::Key(_) => {}
            Message::Quit => return iced::exit(),
        }
        self.rebuild();
        task
    }

    /// После смены темпа и привязки фрагмент снова выравнивается по тактам.
    fn refit(&mut self) {
        if let Some(a) = &self.analysis {
            let f = self.project.timeline.fragment;
            self.project.timeline.fragment = self.project.timeline().with_fragment(f.start_sec, f.end_sec, a.duration).fragment;
        }
    }

    fn poll_export(&mut self) {
        let Some(rx) = &self.export.rx else { return };
        let mut finished = false;
        while let Ok(ev) = rx.try_recv() {
            match ev {
                ExportEvent::Started { encoder, frames } => self.export.status = format!("Кодировщик {encoder}, кадров {frames}"),
                ExportEvent::Progress { frame, frames, fps } => {
                    self.export.progress = frame as f32 / frames.max(1) as f32;
                    self.export.status = format!("{frame} / {frames} · {fps:.0} к/с");
                }
                ExportEvent::Done { path, seconds, encoder } => {
                    self.export.status = format!("Готово за {seconds:.1} с ({encoder}): {}", path.display());
                    self.export.progress = 1.0;
                    self.export.last = Some(path);
                    finished = true;
                }
                ExportEvent::Failed(e) => {
                    self.export.status = format!("Ошибка: {e}");
                    finished = true;
                }
                ExportEvent::Cancelled => {
                    self.export.status = "Экспорт отменён".into();
                    finished = true;
                }
            }
        }
        if finished {
            self.export.running = false;
            self.export.rx = None;
        }
    }

    fn report_fps(&mut self) {
        let elapsed = self.fps.since.elapsed();
        if elapsed < Duration::from_secs(2) {
            return;
        }
        let rendered = preview::RENDERED.load(Ordering::Relaxed) - self.fps.rendered_at;
        let (w, h) = self.preview_size();
        let build = self.fps.build_ms / self.fps.built.max(1) as f64;
        self.fps.text = format!("{:.0} к/с · {w}×{h} · кадр {build:.1} мс", rendered as f64 / elapsed.as_secs_f64());
        if std::env::var_os("LOOPVIZ_FPS_LOG").is_some() {
            println!("[fps] {}", self.fps.text);
        }
        self.fps = Fps { text: self.fps.text.clone(), ..Fps::new() };
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let events = iced::event::listen_with(|e, status, _| match e {
            iced::Event::Window(w @ (window::Event::Resized(_) | window::Event::Rescaled(_) | window::Event::FileDropped(_))) => Some(Message::Window(w)),
            iced::Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) if status == iced::event::Status::Ignored => Some(Message::Key(key)),
            _ => None,
        });
        let mut subs = vec![events, iced::time::every(Duration::from_millis(200)).map(|_| Message::Poll), worker::replies(Message::SceneReady)];
        if self.playing() {
            subs.push(window::frames().map(|_| Message::Tick));
        }
        Subscription::batch(subs)
    }
}

pub fn file_message(path: PathBuf) -> Message {
    match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("mid") | Some("midi") => Message::MidiPicked(Some(path)),
        Some(project::EXTENSION) => Message::OpenPicked(Some(path)),
        _ => Message::AudioPicked(Some(path)),
    }
}

pub fn load_audio(path: &Path, media: MediaRef, restoring: bool) -> Result<LoadedAudio, String> {
    let start = Instant::now();
    let clip = audio::decode(path)?;
    let analysis = analysis::analyze(&clip.mono(), clip.sample_rate);
    Ok(LoadedAudio { media, clip, analysis, took: start.elapsed(), restoring })
}
