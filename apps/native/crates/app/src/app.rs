//! Состояние и логика приложения. Источник правды — проект (`Project`); сцена для рендера собирается из него.
//! Любое изменение проекта попадает в историю (отмена и повтор), а замена несохранённого проекта спрашивает.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use iced::widget::image;
use iced::{keyboard, window, Size, Subscription, Task};
use loopviz_core::analysis::{self, Analysis};
use loopviz_core::audio::{self, Clip};
use loopviz_core::layout::{Slot, LAYOUT_PRESETS};
use loopviz_core::midi::{self, MidiModel, MidiQuery};
use loopviz_core::project::{self, data_dir, MediaRef, Project, Resolution};
use loopviz_core::theme::THEME_PRESETS;
use loopviz_core::timeline::Duration as DurationMode;
use loopviz_mods::fonts::Fonts;
use loopviz_render::export::{self, Codec, ExportConfig, ExportEvent};
use loopviz_render::frame::FrameDraw;
use loopviz_render::scene::{SceneBuilder, SceneSpec, SlotModule};

use crate::catalog::{self, CatalogEntry, ModProblem};
use crate::player::Player;
use crate::preview;
use crate::thumbs;
use crate::waveform::WaveMessage;
use crate::worker::{self, Reply, Request, SceneWorker};

pub const ASPECT: f32 = 9.0 / 16.0;
/// Колонки по краям: 320 px (40 × 8), на окне уже 1400 px — 288 (36 × 8).
pub const COL: f32 = 320.0;
pub const COL_NARROW: f32 = 288.0;
pub const TOP: f32 = 48.0;
pub const BOTTOM: f32 = 136.0;
/// Поля сцены вокруг превью и строка под ним.
pub const STAGE_PAD: f32 = 24.0;
pub const STAGE_CAPTION: f32 = 40.0;

const UNDO_LIMIT: usize = 200;
/// Правки одного поля чаще этого интервала сливаются в один шаг истории (протяжка ползунка).
const UNDO_MERGE: Duration = Duration::from_millis(900);

pub const AUDIO_EXTENSIONS: [&str; 6] = ["wav", "mp3", "flac", "ogg", "aif", "aiff"];

pub struct LoadedAudio {
    pub media: MediaRef,
    pub clip: Clip,
    pub analysis: Analysis,
    /// Восстановление проекта: фрагмент и темп не трогать.
    pub restoring: bool,
}

/// Тема интерфейса: как в системе или своя.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePref {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePref {
    fn next(self) -> ThemePref {
        match self {
            ThemePref::System => ThemePref::Light,
            ThemePref::Light => ThemePref::Dark,
            ThemePref::Dark => ThemePref::System,
        }
    }

    fn parse(s: &str) -> Option<ThemePref> {
        match s {
            "system" => Some(ThemePref::System),
            "light" => Some(ThemePref::Light),
            "dark" => Some(ThemePref::Dark),
            _ => None,
        }
    }
}

/// Настройки пользователя (не проекта): лежат в папке данных.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Settings {
    #[serde(default)]
    theme: ThemePref,
}

fn settings_file() -> PathBuf {
    data_dir().join("settings.json")
}

/// Числовые поля с черновиком ввода.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NumField {
    Bpm,
    BeatsPerBar,
    Repeats,
    Seconds,
}

impl NumField {
    pub fn hint(self) -> &'static str {
        match self {
            NumField::Bpm => "Темп от 20 до 400",
            NumField::BeatsPerBar => "От 1 до 16 долей",
            NumField::Repeats => "От 1 до 999 повторов",
            NumField::Seconds => "От 0,5 до 3600 секунд",
        }
    }
}

/// Действие, которое заменит текущий проект.
#[derive(Clone, Debug)]
pub enum Pending {
    New,
    Open,
    OpenPath(PathBuf),
}

/// Окно с вопросом поверх интерфейса.
#[derive(Clone, Debug)]
pub enum Modal {
    Unsaved(Pending),
    ReplaceMod { dir: PathBuf, id: String },
    RemoveMod { name: String, dir: PathBuf },
}

#[derive(Clone, Copy, Debug)]
pub enum Choice {
    /// Главное действие окна: сохранить, заменить мод, удалить мод.
    Save,
    Discard,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

pub struct Toast {
    pub kind: ToastKind,
    pub text: String,
    pub actions: Vec<(String, Message)>,
    until: Instant,
}

/// Пункт списка «Недавние»: имя файла и папка вместо полного пути.
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub path: PathBuf,
}

impl std::fmt::Display for Recent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = self.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let dir = self.path.parent().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        write!(f, "{name} — {dir}")
    }
}

#[derive(Clone)]
pub enum Message {
    // проект
    NewProject,
    OpenProject,
    OpenFile(PathBuf),
    OpenPicked(Option<PathBuf>),
    SaveProject,
    SaveAs,
    SavePicked(Option<PathBuf>),
    Rename(String),
    OpenRecent(Recent),
    Undo,
    Redo,
    Answer(Choice),
    // источник
    OpenAudio,
    OpenMidi,
    AudioPicked(Option<PathBuf>),
    MidiPicked(Option<PathBuf>),
    AudioLoaded(Arc<Result<LoadedAudio, String>>),
    ToggleTrack(u16, bool),
    Draft(NumField, String),
    DraftDone(NumField),
    BpmScale(f32),
    TapTempo,
    MidiOffset(f32),
    // транспорт
    PlayPause,
    Stop,
    Wave(WaveMessage),
    Snap(bool),
    DurationRepeats(bool),
    FragmentBars(u32),
    // модули
    SelectSlot(Slot),
    SelectModule(Slot, String),
    ClearSlot(Slot),
    SetParam(String, serde_json::Value),
    PickImage(String),
    ImagePicked(String, Option<PathBuf>),
    ResetParams,
    TogglePicker,
    Thumbs(u64, Arc<Result<thumbs::Thumbs, String>>),
    // раскладка
    LayoutPreset(String),
    ZoneVisible(Slot, bool),
    ZoneMove(usize, isize),
    Split(Slot, Slot, f32),
    Gap(f32),
    Feather(f32),
    // тема и пост
    ThemePreset(String),
    AccentSwatch(f32, f32),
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
    ToggleExportPanel,
    ExportResolution(Resolution),
    ExportFps(u32),
    ExportCodec(String),
    StartExport,
    ExportPathPicked(Option<PathBuf>),
    CancelExport,
    OpenVideo,
    RevealExport,
    // моды
    InstallMod,
    ModFolderPicked(Option<PathBuf>),
    ReloadMods,
    RevealMods,
    AskRemoveMod(String),
    // вид
    ToggleSection(&'static str),
    ToggleFocus,
    ToggleGrid,
    DismissToast,
    CycleTheme,
    SystemTheme(iced::theme::Mode),
    // служебное
    TakeScreenshot,
    Screenshot(window::Screenshot),
    SceneReady(Arc<Reply>),
    Tick,
    Poll,
    Window(window::Event),
    CloseRequested,
    ScaleFactor(f32),
    Key(keyboard::Key, keyboard::Modifiers),
    Quit,
}

impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Message")
    }
}

/// Группа правки для слияния шагов истории: одно поле, тронутое подряд, — один шаг.
fn edit_group(m: &Message) -> String {
    match m {
        Message::SetParam(k, _) => format!("param:{k}"),
        Message::Draft(f, _) => format!("draft:{f:?}"),
        Message::Split(a, b, _) => format!("split:{a:?}{b:?}"),
        Message::SlotGlow(s, _) => format!("glow:{s:?}"),
        other => format!("{:?}", std::mem::discriminant(other)),
    }
}

/// Частые служебные сообщения: проект они не меняют, история для них не снимается.
fn is_background(m: &Message) -> bool {
    matches!(
        m,
        Message::Tick
            | Message::Poll
            | Message::SceneReady(_)
            | Message::Window(_)
            | Message::ScaleFactor(_)
            | Message::Screenshot(_)
            | Message::TakeScreenshot
            | Message::Thumbs(..)
            | Message::SystemTheme(_)
            | Message::CycleTheme
    )
}

pub struct ExportState {
    pub running: bool,
    pub cancel: Arc<AtomicBool>,
    pub rx: Option<mpsc::Receiver<ExportEvent>>,
    pub progress: f32,
    pub frame: u32,
    pub frames: u32,
    pub preparing: bool,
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
    mods_sig: u64,
    polls: u32,
    /// Хост для чтения модов в каталог (в потоке интерфейса, только при загрузке каталога).
    inspector: SceneBuilder,
    fonts: Arc<Fonts>,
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
    pub export_panel: bool,
    pub frame: Option<Arc<FrameDraw>>,
    pub window: Size,
    pub scale: f32,
    pub fps: Fps,
    /// Свёрнутые разделы левой панели.
    pub collapsed: HashSet<&'static str>,
    /// Позиция для превью без звука (перемотка на паузе).
    paused_t: f32,
    // ввод и обратная связь
    pub drafts: HashMap<NumField, String>,
    taps: Vec<Instant>,
    pub toast: Option<Toast>,
    pub modal: Option<Modal>,
    after_save: Option<Pending>,
    pub audio_loading: Option<String>,
    pub source_error: Option<String>,
    pub drag_hover: bool,
    pub focus_mode: bool,
    pub picker_open: bool,
    /// Слой проверки вёрстки: сетка и направляющие.
    pub grid: bool,
    /// Тема интерфейса: выбор пользователя и то, что сейчас у системы.
    pub theme_pref: ThemePref,
    pub system_dark: bool,
    // история
    undo: Vec<Project>,
    redo: Vec<Project>,
    last_edit: Option<(String, Instant)>,
    reset_history: bool,
    /// Шаг по истории (отмена или повтор): сам он в историю не пишется.
    history_moved: bool,
    in_update: bool,
    // миниатюры модулей
    pub thumbs: HashMap<String, image::Handle>,
    thumbs_gen: u64,
    thumbs_due: Option<Instant>,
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
        let worker = SceneWorker::spawn(fonts.clone());
        let recent: Vec<PathBuf> = std::fs::read_to_string(recent_file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let mut app = App {
            project: Project::default(),
            path: None,
            dirty: false,
            autosave_due: None,
            recent,
            catalog,
            mod_problems,
            mods_sig: catalog::signature(),
            polls: 0,
            inspector,
            fonts,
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
            export: ExportState { running: false, cancel: Arc::new(AtomicBool::new(false)), rx: None, progress: 0.0, frame: 0, frames: 0, preparing: false, last: None },
            export_panel: false,
            frame: None,
            window: Size::new(1400.0, 900.0),
            scale: 1.0,
            fps: Fps::new(),
            collapsed: ["theme-fine"].into_iter().collect(),
            paused_t: 0.0,
            drafts: HashMap::new(),
            taps: Vec::new(),
            toast: None,
            modal: None,
            after_save: None,
            audio_loading: None,
            source_error: None,
            drag_hover: false,
            focus_mode: false,
            picker_open: false,
            grid: std::env::var_os("LOOPVIZ_GRID").is_some(),
            theme_pref: std::fs::read_to_string(settings_file()).ok().and_then(|t| serde_json::from_str::<Settings>(&t).ok()).unwrap_or_default().theme,
            system_dark: false,
            undo: Vec::new(),
            redo: Vec::new(),
            last_edit: None,
            reset_history: false,
            history_moved: false,
            in_update: false,
            thumbs: HashMap::new(),
            thumbs_gen: 0,
            thumbs_due: Some(Instant::now()),
        };
        // LOOPVIZ_THEME=light|dark|system — тема на один запуск, без сохранения (для проверок).
        if let Some(t) = std::env::var("LOOPVIZ_THEME").ok().as_deref().and_then(ThemePref::parse) {
            app.theme_pref = t;
        }
        app.apply_theme();
        let mut tasks = vec![window::oldest().and_then(window::scale_factor).map(Message::ScaleFactor), iced::system::theme().map(Message::SystemTheme)];
        // Состояния интерфейса для снимков: LOOPVIZ_UI=picker,export,focus,unsaved,toast.
        if let Ok(list) = std::env::var("LOOPVIZ_UI") {
            for t in list.split(',').map(str::trim) {
                match t {
                    "picker" => app.picker_open = true,
                    "export" => app.export_panel = true,
                    "focus" => app.focus_mode = true,
                    "unsaved" => app.modal = Some(Modal::Unsaved(Pending::New)),
                    "toast" => app.notify_with(ToastKind::Success, "Ролик готов: demo_1080p_60.mp4 · 31,2\u{00A0}МБ · за 6\u{00A0}с", vec![("ОТКРЫТЬ".into(), Message::OpenVideo), ("ПОКАЗАТЬ В ПАПКЕ".into(), Message::RevealExport)]),
                    _ => {}
                }
            }
        }
        if let Ok(list) = std::env::var("LOOPVIZ_COLLAPSED") {
            app.collapsed.extend(crate::view::SECTIONS.iter().copied().filter(|s| list.split(',').any(|x| x.trim() == *s)));
        }
        // Снимок окна для проверок оформления: LOOPVIZ_SCREENSHOT=файл.png, LOOPVIZ_SCREENSHOT_AT=секунд.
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
            match file_message(&a) {
                Ok(m) => tasks.push(Task::done(m)),
                Err(e) => app.notify(ToastKind::Error, e),
            }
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

    /// Текст числового поля: черновик, пока пользователь печатает, иначе значение проекта.
    pub fn field_text(&self, f: NumField) -> String {
        if let Some(d) = self.drafts.get(&f) {
            return d.clone();
        }
        let tl = self.project.timeline();
        match f {
            NumField::Bpm => format!("{}", self.project.source.bpm),
            NumField::BeatsPerBar => self.project.source.beats_per_bar.to_string(),
            NumField::Repeats => match tl.duration {
                DurationMode::Repeats { repeats } => repeats.to_string(),
                _ => String::new(),
            },
            NumField::Seconds => match tl.duration {
                DurationMode::Seconds { seconds } => format!("{seconds}"),
                _ => String::new(),
            },
        }
    }

    /// Черновик есть и не проходит проверку.
    pub fn field_invalid(&self, f: NumField) -> bool {
        self.drafts.get(&f).is_some_and(|s| parse_field(f, s).is_none())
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
        // Крупно: без боковых панелей, верхней полосы и транспорта.
        let (side, bars) = if self.focus_mode { (0.0, 0.0) } else { (self.col() * 2.0, TOP + BOTTOM) };
        let w = (self.window.width - side - STAGE_PAD * 2.0).max(90.0);
        let h = (self.window.height - bars - STAGE_PAD * 2.0 - STAGE_CAPTION).max(160.0);
        let h = h.min(w / ASPECT);
        let w = h * ASPECT;
        (((w * self.scale).round() as u32).max(2), ((h * self.scale).round() as u32).max(2))
    }

    /// Ширина боковой колонки: левая панель, инспектор и соответствующие части верхней полосы и транспорта.
    pub fn col(&self) -> f32 {
        if self.window.width < 1400.0 { COL_NARROW } else { COL }
    }

    /// Время ролика внутри фрагмента.
    pub fn time(&self) -> f32 {
        // Перемотка на паузе сдвигает позицию плеера, поэтому она и есть время превью.
        self.player.as_ref().map_or(self.paused_t, |p| p.position())
    }

    pub fn playing(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.is_playing())
    }

    /// Тёмная ли тема сейчас на деле (с учётом системы).
    pub fn dark(&self) -> bool {
        match self.theme_pref {
            ThemePref::System => self.system_dark,
            ThemePref::Light => false,
            ThemePref::Dark => true,
        }
    }

    fn apply_theme(&self) {
        crate::style::set_dark(self.dark());
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Оценка размера ролика в мегабайтах по битрейту кодировщика и звуку.
    pub fn export_size_estimate(&self) -> f32 {
        let e = &self.project.export;
        let uhd = e.resolution == Resolution::Uhd;
        let video = match (e.codec.as_str(), uhd) {
            ("hevc", false) => 16.0,
            ("hevc", true) => 45.0,
            (_, false) => 20.0,
            (_, true) => 60.0,
        };
        let audio = if self.clip.is_some() { 0.32 } else { 0.0 };
        (video + audio) * self.project.timeline().total_duration() / 8.0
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

    // ---------- уведомления ----------

    pub fn notify(&mut self, kind: ToastKind, text: impl Into<String>) {
        self.notify_with(kind, text, Vec::new());
    }

    pub fn notify_with(&mut self, kind: ToastKind, text: impl Into<String>, actions: Vec<(String, Message)>) {
        let secs = match kind {
            ToastKind::Error => 10,
            _ if !actions.is_empty() => 8,
            _ => 4,
        };
        self.toast = Some(Toast { kind, text: text.into(), actions, until: Instant::now() + Duration::from_secs(secs) });
    }

    // ---------- история ----------

    fn record(&mut self, before: Project, group: String) {
        let now = Instant::now();
        let merge = self.last_edit.as_ref().is_some_and(|(g, t)| *g == group && now.duration_since(*t) < UNDO_MERGE);
        if !merge {
            self.undo.push(before);
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last_edit = Some((group, now));
    }

    /// Возвращает состояние проекта из истории; если сменились файлы, они подгружаются заново.
    fn restore(&mut self, p: Project) -> Task<Message> {
        self.drafts.clear();
        self.last_edit = None;
        let task = if p.media != self.project.media {
            let path = self.path.clone();
            self.adopt(p, path)
        } else {
            self.project = p;
            Task::none()
        };
        self.changed();
        task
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
        self.drafts.clear();
        self.source_error = None;
        let mut tasks = Vec::new();
        if let Some(m) = self.project.media.midi.clone() {
            match midi::load(&project::media_path(&m)) {
                Ok(model) => self.midi_model = Some(model),
                Err(e) => self.source_error = Some(format!("MIDI проекта не найден ({}): {e}", m.name)),
            }
        }
        if let Some(a) = self.project.media.audio.clone() {
            let path = project::media_path(&a);
            self.audio_loading = Some(a.name.clone());
            tasks.push(Task::perform(
                async move { tokio::task::spawn_blocking(move || load_audio(&path, a, true)).await.unwrap_or_else(|e| Err(e.to_string())) },
                |r| Message::AudioLoaded(Arc::new(r)),
            ));
        }
        self.want_thumbs();
        self.sync();
        Task::batch(tasks)
    }

    /// Выполняет замену проекта, когда несохранённого нет или пользователь ответил.
    fn perform(&mut self, pending: Pending) -> Task<Message> {
        match pending {
            Pending::New => {
                let task = self.adopt(Project::default(), None);
                self.reset_history = true;
                self.autosave_due = Some(Instant::now());
                self.notify(ToastKind::Info, "Новый проект");
                task
            }
            Pending::Open => Task::perform(
                async { rfd::AsyncFileDialog::new().add_filter("Проект LoopViz", &[project::EXTENSION]).pick_file().await.map(|f| f.path().to_path_buf()) },
                Message::OpenPicked,
            ),
            Pending::OpenPath(path) => match Project::load(&path) {
                Ok(p) => {
                    self.remember(&path);
                    let name = p.name.clone();
                    let task = self.adopt(p, Some(path));
                    self.reset_history = true;
                    self.autosave_due = Some(Instant::now());
                    self.notify(ToastKind::Success, format!("Открыт проект «{name}»"));
                    task
                }
                Err(e) => {
                    self.notify(ToastKind::Error, format!("Проект не открыт: {e}"));
                    Task::none()
                }
            },
        }
    }

    /// Замена проекта: при несохранённых изменениях сначала вопрос.
    fn guarded(&mut self, pending: Pending) -> Task<Message> {
        if self.dirty {
            self.modal = Some(Modal::Unsaved(pending));
            Task::none()
        } else {
            self.perform(pending)
        }
    }

    fn remember(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(8);
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::write(recent_file(), serde_json::to_string(&self.recent).unwrap_or_default());
    }

    fn save_to(&mut self, path: PathBuf) -> bool {
        let path = if path.extension().is_some() { path } else { path.with_extension(project::EXTENSION) };
        match self.project.save(&path) {
            Ok(()) => {
                self.dirty = false;
                self.notify(ToastKind::Success, format!("Сохранено: {}", path.display()));
                self.remember(&path);
                self.path = Some(path);
                true
            }
            Err(e) => {
                self.notify(ToastKind::Error, format!("Не сохранено: {e}"));
                false
            }
        }
    }

    fn save_as_dialog(&self) -> Task<Message> {
        let name = format!("{}.{}", self.project.name, project::EXTENSION);
        Task::perform(
            async move { rfd::AsyncFileDialog::new().set_file_name(&name).add_filter("Проект LoopViz", &[project::EXTENSION]).save_file().await.map(|f| f.path().to_path_buf()) },
            Message::SavePicked,
        )
    }

    fn autosave(&mut self, force: bool) {
        if force || self.autosave_due.is_some_and(|t| Instant::now() >= t) {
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
        self.audio_loading = None;
        self.source_error = None;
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
            self.drafts.clear();
        }
        self.peaks = Some(Arc::new(a.peaks.clone()));
        match Player::new(&loaded.clip) {
            Ok(p) => {
                if std::env::var("LOOPVIZ_AUTOPLAY").as_deref() == Ok("1") {
                    p.play();
                }
                self.player = Some(p);
            }
            Err(e) => self.notify(ToastKind::Error, format!("Нет звука: {e}")),
        }
        self.analysis = Some(Arc::new(loaded.analysis));
        self.clip = Some(Arc::new(loaded.clip));
        self.want_thumbs();
        self.sync();
    }

    fn set_midi(&mut self, path: &Path) {
        let result = project::store_media(path).and_then(|(r, cached)| midi::load(&cached).map(|m| (r, m)));
        match result {
            Ok((r, model)) => {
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
                self.source_error = None;
                self.drafts.clear();
                self.refit();
                self.want_thumbs();
                self.changed();
            }
            Err(e) => {
                self.source_error = Some(format!("MIDI не прочитан: {e}"));
                self.notify(ToastKind::Error, format!("MIDI не прочитан: {e}"));
            }
        }
    }

    /// Применяет значение числового поля, уже прошедшее проверку.
    fn apply_field(&mut self, f: NumField, v: f32) {
        match f {
            NumField::Bpm => {
                self.project.source.bpm = v;
                self.project.source.bpm_from_midi = false;
                self.bpm_estimated = false;
                self.refit();
            }
            NumField::BeatsPerBar => {
                self.project.source.beats_per_bar = v as u32;
                self.refit();
            }
            NumField::Repeats => self.project.timeline.duration = DurationMode::Repeats { repeats: v as u32 },
            NumField::Seconds => self.project.timeline.duration = DurationMode::Seconds { seconds: v },
        }
        self.changed();
    }

    fn set_bpm(&mut self, bpm: f32) {
        self.drafts.remove(&NumField::Bpm);
        self.apply_field(NumField::Bpm, ((bpm * 10.0).round() / 10.0).clamp(20.0, 400.0));
    }

    fn seek_local(&mut self, local: f32) {
        let len = self.project.timeline().fragment_length().max(0.0);
        let local = local.clamp(0.0, len);
        if let Some(p) = &self.player {
            p.seek(local);
        }
        self.paused_t = local;
    }

    // ---------- миниатюры ----------

    fn want_thumbs(&mut self) {
        self.thumbs_due = Some(Instant::now() + Duration::from_millis(700));
    }

    fn start_thumbs(&mut self) -> Task<Message> {
        self.thumbs_due = None;
        self.thumbs_gen += 1;
        let generation = self.thumbs_gen;
        let entries = self
            .catalog
            .iter()
            .filter(|e| !e.hidden)
            .map(|e| (e.id.clone(), e.slot, e.source.clone(), self.project.modules.params(e.slot, &e.id)))
            .collect();
        let job = thumbs::Job { entries, base: self.spec.clone() };
        let fonts = self.fonts.clone();
        Task::perform(
            async move { tokio::task::spawn_blocking(move || thumbs::render(job, fonts)).await.unwrap_or_else(|e| Err(e.to_string())) },
            move |r| Message::Thumbs(generation, Arc::new(r)),
        )
    }

    // ---------- обновление ----------

    pub fn update(&mut self, message: Message) -> Task<Message> {
        if self.in_update || is_background(&message) {
            return self.handle(message);
        }
        self.in_update = true;
        let group = edit_group(&message);
        let before = self.project.clone();
        let task = self.handle(message);
        self.in_update = false;
        if std::mem::take(&mut self.history_moved) {
            self.last_edit = None;
        } else if std::mem::take(&mut self.reset_history) {
            self.undo.clear();
            self.redo.clear();
            self.last_edit = None;
        } else if self.project != before {
            self.record(before, group);
        }
        self.rebuild();
        task
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        let mut task = Task::none();
        match message {
            Message::NewProject => return self.guarded(Pending::New),
            Message::OpenProject => return self.guarded(Pending::Open),
            Message::OpenFile(path) | Message::OpenRecent(Recent { path }) => return self.guarded(Pending::OpenPath(path)),
            Message::OpenPicked(Some(path)) => task = self.perform(Pending::OpenPath(path)),
            Message::SaveProject => match self.path.clone() {
                Some(p) => {
                    self.save_to(p);
                }
                None => return self.save_as_dialog(),
            },
            Message::SaveAs => return self.save_as_dialog(),
            Message::SavePicked(Some(p)) => {
                if self.save_to(p) {
                    if let Some(next) = self.after_save.take() {
                        task = self.perform(next);
                    }
                } else {
                    self.after_save = None;
                }
            }
            Message::SavePicked(None) => self.after_save = None,
            Message::Answer(choice) => match (self.modal.take(), choice) {
                (_, Choice::Cancel) | (None, _) => {}
                (Some(Modal::Unsaved(next)), Choice::Save) => match self.path.clone() {
                    Some(p) => {
                        if self.save_to(p) {
                            task = self.perform(next);
                        }
                    }
                    None => {
                        self.after_save = Some(next);
                        return self.save_as_dialog();
                    }
                },
                (Some(Modal::Unsaved(next)), Choice::Discard) => task = self.perform(next),
                (Some(Modal::ReplaceMod { .. } | Modal::RemoveMod { .. }), Choice::Discard) => {}
                (Some(Modal::ReplaceMod { dir, .. }), Choice::Save) => match catalog::install(&dir, true) {
                    Ok(id) => return self.installed(id, "заменён"),
                    Err(e) => self.notify(ToastKind::Error, format!("Мод не установлен: {e}")),
                },
                (Some(Modal::RemoveMod { name, dir }), Choice::Save) => match catalog::remove(&dir) {
                    Ok(()) => {
                        self.reload_mods();
                        self.notify(ToastKind::Info, format!("Мод «{name}» удалён"));
                    }
                    Err(e) => self.notify(ToastKind::Error, format!("Мод не удалён: {e}")),
                },
            },
            Message::Rename(name) => {
                self.project.name = name;
                self.changed();
            }
            Message::Undo => {
                if let Some(p) = self.undo.pop() {
                    self.history_moved = true;
                    self.redo.push(self.project.clone());
                    task = self.restore(p);
                }
            }
            Message::Redo => {
                if let Some(p) = self.redo.pop() {
                    self.history_moved = true;
                    self.undo.push(self.project.clone());
                    task = self.restore(p);
                }
            }
            Message::OpenAudio => {
                return Task::perform(
                    async { rfd::AsyncFileDialog::new().add_filter("Аудио", &AUDIO_EXTENSIONS).pick_file().await.map(|f| f.path().to_path_buf()) },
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
                self.audio_loading = Some(path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                self.source_error = None;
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
                Ok(Err(e)) => {
                    self.audio_loading = None;
                    self.source_error = Some(format!("Аудио не прочитано: {e}"));
                    self.notify(ToastKind::Error, format!("Аудио не прочитано: {e}"));
                }
                Err(_) => {}
            },
            Message::MidiPicked(Some(path)) => self.set_midi(&path),
            Message::AudioPicked(None) | Message::MidiPicked(None) | Message::OpenPicked(None) | Message::ExportPathPicked(None) | Message::ModFolderPicked(None) => {}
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
            Message::Draft(f, s) => {
                let parsed = parse_field(f, &s);
                self.drafts.insert(f, s);
                if let Some(v) = parsed {
                    self.apply_field(f, v);
                }
            }
            Message::DraftDone(f) => {
                self.drafts.remove(&f);
            }
            Message::BpmScale(k) => self.set_bpm(self.project.source.bpm * k),
            Message::TapTempo => {
                let now = Instant::now();
                if self.taps.last().is_some_and(|t| now.duration_since(*t) > Duration::from_secs(2)) {
                    self.taps.clear();
                }
                self.taps.push(now);
                if self.taps.len() > 8 {
                    self.taps.remove(0);
                }
                if self.taps.len() >= 3 {
                    let span = self.taps.last().unwrap().duration_since(self.taps[0]).as_secs_f32();
                    let bpm = 60.0 * (self.taps.len() - 1) as f32 / span.max(0.05);
                    self.set_bpm(bpm);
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
                self.seek_local(t - f.start_sec);
            }
            Message::Snap(on) => {
                self.project.timeline.snap = on;
                self.refit();
                self.changed();
            }
            Message::DurationRepeats(on) => {
                let tl = self.project.timeline();
                self.project.timeline.duration = if on {
                    DurationMode::Repeats { repeats: (tl.total_duration() / tl.fragment_length().max(0.01)).round().max(1.0) as u32 }
                } else {
                    DurationMode::Seconds { seconds: (tl.total_duration() * 10.0).round() / 10.0 }
                };
                self.drafts.remove(&NumField::Repeats);
                self.drafts.remove(&NumField::Seconds);
                self.changed();
            }
            Message::FragmentBars(n) => {
                if let Some(an) = &self.analysis {
                    let tl = self.project.timeline();
                    let start = tl.fragment.start_sec;
                    let end = (start + n as f32 * tl.seconds_per_bar()).min(an.duration);
                    self.project.timeline.fragment = tl.with_fragment(start, end, an.duration).fragment;
                    self.changed();
                }
            }
            Message::SelectSlot(s) => {
                self.selected_slot = s;
                self.picker_open = false;
                self.focus_mode = false;
            }
            Message::SelectModule(slot, id) => {
                self.project.modules.select(slot, Some(id));
                self.selected_slot = slot;
                self.picker_open = false;
                self.changed();
            }
            Message::ClearSlot(slot) => {
                self.project.modules.select(slot, None);
                self.changed();
                self.notify_with(ToastKind::Info, format!("Слой «{}» выключен", slot.label().to_lowercase()), vec![("ОТМЕНИТЬ".into(), Message::Undo)]);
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
                Ok((r, _)) => return self.handle(Message::SetParam(key, serde_json::json!(format!("media:{}.{}", r.hash, r.ext)))),
                Err(e) => self.notify(ToastKind::Error, format!("Картинка не добавлена: {e}")),
            },
            Message::ImagePicked(_, None) => {}
            Message::ResetParams => {
                if let Some(id) = self.module_id(self.selected_slot) {
                    let before = self.project.modules.params(self.selected_slot, &id);
                    self.project.modules.reset_params(self.selected_slot, &id);
                    if self.project.modules.params(self.selected_slot, &id) != before {
                        self.changed();
                        self.notify_with(ToastKind::Info, "Параметры модуля сброшены", vec![("ОТМЕНИТЬ".into(), Message::Undo)]);
                    }
                }
            }
            Message::TogglePicker => self.picker_open = !self.picker_open,
            Message::Thumbs(generation, result) => {
                if generation == self.thumbs_gen {
                    match result.as_ref() {
                        Ok(list) => self.thumbs = list.iter().cloned().collect(),
                        Err(e) => eprintln!("[thumbs] {e}"),
                    }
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
                    self.want_thumbs();
                    self.changed();
                }
            }
            Message::AccentSwatch(h, c) => {
                self.project.theme.accent.h = h;
                self.project.theme.accent.c = c;
                self.want_thumbs();
                self.changed();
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
            Message::ToggleExportPanel => self.export_panel = !self.export_panel,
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
                if self.analysis.is_none() {
                    self.notify(ToastKind::Error, "Сначала добавьте аудио: по нему считается длина ролика");
                    return Task::none();
                }
                self.export_panel = false;
                let name = format!("{}_{}_{}.mp4", self.project.name.replace(['/', '\\'], "_"), if self.project.export.resolution == Resolution::Uhd { "4k" } else { "1080p" }, self.project.export.fps);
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
                self.export.preparing = true;
                self.export.progress = 0.0;
                self.export.frame = 0;
            }
            Message::CancelExport => self.export.cancel.store(true, Ordering::Relaxed),
            Message::OpenVideo => {
                if let Some(p) = &self.export.last {
                    catalog::open_path(p);
                }
            }
            Message::RevealExport => {
                if let Some(p) = &self.export.last {
                    catalog::reveal_file(p);
                }
            }
            Message::InstallMod => {
                return Task::perform(async { rfd::AsyncFileDialog::new().set_title("Папка мода с manifest.json").pick_folder().await.map(|f| f.path().to_path_buf()) }, Message::ModFolderPicked)
            }
            Message::ModFolderPicked(Some(dir)) => match catalog::install(&dir, false) {
                Ok(id) => return self.installed(id, "установлен"),
                Err(e) if e.starts_with("EXISTS:") => self.modal = Some(Modal::ReplaceMod { dir, id: e[7..].to_string() }),
                Err(e) => self.notify(ToastKind::Error, format!("Мод не установлен: {e}")),
            },
            Message::ReloadMods => {
                self.reload_mods();
                self.notify(ToastKind::Info, "Моды перечитаны");
            }
            Message::RevealMods => catalog::reveal(&catalog::mods_dir()),
            Message::AskRemoveMod(id) => {
                if let Some(e) = self.entry(&id) {
                    if let Some(dir) = e.dir.clone() {
                        self.modal = Some(Modal::RemoveMod { name: e.name.clone(), dir });
                    }
                }
            }
            Message::ToggleSection(name) => {
                if !self.collapsed.remove(name) {
                    self.collapsed.insert(name);
                }
            }
            Message::ToggleFocus => self.focus_mode = !self.focus_mode,
            Message::ToggleGrid => self.grid = !self.grid,
            Message::SystemTheme(mode) => {
                self.system_dark = mode == iced::theme::Mode::Dark;
                self.apply_theme();
            }
            Message::CycleTheme => {
                self.theme_pref = self.theme_pref.next();
                self.apply_theme();
                let _ = std::fs::create_dir_all(data_dir());
                let _ = std::fs::write(settings_file(), serde_json::to_string(&Settings { theme: self.theme_pref }).unwrap_or_default());
            }
            Message::DismissToast => self.toast = None,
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
            Message::SceneReady(reply) => {
                self.frame = Some(reply.frame.clone());
                self.scene_errors = reply.errors.clone();
                self.fps.build_ms += reply.build_ms;
                self.fps.built += 1;
                self.scene_busy = false;
                // Если за время сборки что-то поменялось, нужен следующий кадр; при воспроизведении его просит тик.
                if self.scene_pending {
                    self.rebuild();
                }
            }
            Message::Tick => {
                self.report_fps();
                self.rebuild();
            }
            Message::Poll => {
                self.poll_export();
                self.autosave(false);
                if self.toast.as_ref().is_some_and(|t| Instant::now() >= t.until) {
                    self.toast = None;
                }
                self.polls += 1;
                if self.polls % 5 == 0 && catalog::signature() != self.mods_sig {
                    self.reload_mods();
                    self.notify(ToastKind::Info, "Папка модов изменилась: моды перечитаны");
                    self.rebuild();
                }
                if self.thumbs_due.is_some_and(|t| Instant::now() >= t) && !self.catalog.is_empty() {
                    return self.start_thumbs();
                }
            }
            Message::Window(window::Event::Resized(size)) => {
                self.window = size;
                self.rebuild();
            }
            Message::Window(window::Event::Rescaled(s)) | Message::ScaleFactor(s) => {
                self.scale = s;
                self.rebuild();
            }
            Message::Window(window::Event::FileHovered(_)) => self.drag_hover = true,
            Message::Window(window::Event::FilesHoveredLeft) => self.drag_hover = false,
            Message::Window(window::Event::FileDropped(path)) => {
                self.drag_hover = false;
                return match file_message(&path) {
                    Ok(m) => self.update(m),
                    Err(e) => {
                        self.notify(ToastKind::Error, e);
                        Task::none()
                    }
                };
            }
            Message::Window(_) => {}
            Message::CloseRequested => {
                // Последние правки не ждут двухсекундного автосохранения.
                if self.autosave_due.is_some() {
                    self.autosave(true);
                }
                return iced::exit();
            }
            Message::Key(key, mods) => return self.key(key, mods),
            Message::Quit => return iced::exit(),
        }
        task
    }

    fn installed(&mut self, id: String, verb: &str) -> Task<Message> {
        self.reload_mods();
        let full = format!("mod.{id}");
        if let Some(e) = self.entry(&full).cloned() {
            self.notify(ToastKind::Success, format!("Мод «{}» {verb} и выбран в слое «{}»", e.name, e.slot.label().to_lowercase()));
            return self.handle(Message::SelectModule(e.slot, e.id));
        }
        self.notify(ToastKind::Error, format!("Мод «{id}» {verb}, но не загрузился: причина в разделе «Моды»"));
        Task::none()
    }

    fn reload_mods(&mut self) {
        let (c, p) = catalog::load(&mut self.inspector);
        self.catalog = c;
        self.mod_problems = p;
        self.mods_sig = catalog::signature();
        self.want_thumbs();
        // Слоты с модами пользователя перечитываются: источник мог измениться.
        self.sync();
    }

    fn key(&mut self, key: keyboard::Key, mods: keyboard::Modifiers) -> Task<Message> {
        use keyboard::key::Named;
        use keyboard::Key;
        if self.modal.is_some() {
            return match key {
                Key::Named(Named::Escape) => self.handle(Message::Answer(Choice::Cancel)),
                _ => Task::none(),
            };
        }
        let cmd = mods.command();
        let shift = mods.shift();
        let msg = match key.as_ref() {
            Key::Character(c) if cmd => match (c.to_lowercase().as_str(), shift) {
                ("n" | "т", _) => Some(Message::NewProject),
                ("o" | "щ", _) => Some(Message::OpenProject),
                ("s" | "ы", false) => Some(Message::SaveProject),
                ("s" | "ы", true) => Some(Message::SaveAs),
                ("z" | "я", false) => Some(Message::Undo),
                ("z" | "я", true) | ("y" | "н", _) => Some(Message::Redo),
                ("e" | "у", _) => Some(Message::StartExport),
                ("g" | "п", true) => Some(Message::ToggleGrid),
                _ => None,
            },
            Key::Character(c) if !cmd && (c == "f" || c == "а") => Some(Message::ToggleFocus),
            Key::Named(Named::Space) if !cmd => Some(Message::PlayPause),
            Key::Named(Named::Escape) => {
                if self.export_panel {
                    self.export_panel = false;
                } else if self.picker_open {
                    self.picker_open = false;
                } else if self.focus_mode {
                    self.focus_mode = false;
                } else {
                    self.toast = None;
                }
                None
            }
            Key::Named(Named::ArrowLeft | Named::ArrowRight) if !cmd => {
                let tl = self.project.timeline();
                let step = if shift { tl.seconds_per_bar() } else { tl.seconds_per_bar() / tl.beats_per_bar.max(1) as f32 };
                let dir = if matches!(key.as_ref(), Key::Named(Named::ArrowLeft)) { -1.0 } else { 1.0 };
                let t = self.time() + dir * step;
                self.seek_local(t);
                None
            }
            Key::Named(Named::Home) => {
                self.seek_local(0.0);
                None
            }
            Key::Named(Named::Tab) => return if shift { iced::widget::operation::focus_previous() } else { iced::widget::operation::focus_next() },
            _ => None,
        };
        match msg {
            Some(m) => self.handle(m),
            None => Task::none(),
        }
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
        let mut done: Option<(PathBuf, f32)> = None;
        let mut failed: Option<String> = None;
        let mut cancelled = false;
        while let Ok(ev) = rx.try_recv() {
            match ev {
                ExportEvent::Started { frames, .. } => {
                    self.export.frames = frames;
                    self.export.preparing = false;
                }
                ExportEvent::Progress { frame, frames, .. } => {
                    self.export.progress = frame as f32 / frames.max(1) as f32;
                    self.export.frame = frame;
                    self.export.frames = frames;
                }
                ExportEvent::Done { path, seconds, .. } => {
                    done = Some((path, seconds));
                    finished = true;
                }
                ExportEvent::Failed(e) => {
                    failed = Some(e);
                    finished = true;
                }
                ExportEvent::Cancelled => {
                    cancelled = true;
                    finished = true;
                }
            }
        }
        if finished {
            self.export.running = false;
            self.export.preparing = false;
            self.export.rx = None;
        }
        if let Some((path, seconds)) = done {
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) as f64 / 1e6;
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            self.export.last = Some(path);
            self.notify_with(
                ToastKind::Success,
                format!("Ролик готов: {name} · {}\u{00A0}МБ · за {seconds:.0}\u{00A0}с", format!("{size:.1}").replace('.', ",")),
                vec![("ОТКРЫТЬ".into(), Message::OpenVideo), ("ПОКАЗАТЬ В ПАПКЕ".into(), Message::RevealExport)],
            );
        }
        if let Some(e) = failed {
            self.notify(ToastKind::Error, format!("Экспорт не удался: {e}"));
        }
        if cancelled {
            self.notify(ToastKind::Info, "Экспорт отменён");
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
            iced::Event::Window(w @ (window::Event::Resized(_) | window::Event::Rescaled(_) | window::Event::FileDropped(_) | window::Event::FileHovered(_) | window::Event::FilesHoveredLeft)) => {
                Some(Message::Window(w))
            }
            iced::Event::Window(window::Event::CloseRequested) => Some(Message::CloseRequested),
            // Сочетания с Ctrl работают и из полей ввода; остальные клавиши — только если поле их не взяло.
            iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) if status == iced::event::Status::Ignored || modifiers.command() => {
                Some(Message::Key(key, modifiers))
            }
            _ => None,
        });
        let mut subs = vec![
            events,
            iced::time::every(Duration::from_millis(200)).map(|_| Message::Poll),
            worker::replies(Message::SceneReady),
            iced::system::theme_changes().map(Message::SystemTheme),
        ];
        if self.playing() {
            subs.push(window::frames().map(|_| Message::Tick));
        }
        Subscription::batch(subs)
    }
}

/// Проверка числового поля: значение в допустимых пределах или None.
pub fn parse_field(f: NumField, s: &str) -> Option<f32> {
    let s = s.trim().replace(',', ".");
    match f {
        NumField::Bpm => s.parse::<f32>().ok().filter(|v| (20.0..=400.0).contains(v)),
        NumField::BeatsPerBar => s.parse::<u32>().ok().filter(|v| (1..=16).contains(v)).map(|v| v as f32),
        NumField::Repeats => s.parse::<u32>().ok().filter(|v| (1..=999).contains(v)).map(|v| v as f32),
        NumField::Seconds => s.parse::<f32>().ok().filter(|v| (0.5..=3600.0).contains(v)),
    }
}

/// Что делать с файлом из аргументов или перетаскивания.
pub fn file_message(path: &Path) -> Result<Message, String> {
    let ext = path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "mid" | "midi" => Ok(Message::MidiPicked(Some(path.to_path_buf()))),
        e if e == project::EXTENSION => Ok(Message::OpenFile(path.to_path_buf())),
        e if AUDIO_EXTENSIONS.contains(&e) => Ok(Message::AudioPicked(Some(path.to_path_buf()))),
        _ => Err(format!(
            "«{}» не подходит. LoopViz принимает аудио (WAV, MP3, FLAC, OGG, AIFF), MIDI и проекты .loopviz",
            path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        )),
    }
}

pub fn load_audio(path: &Path, media: MediaRef, restoring: bool) -> Result<LoadedAudio, String> {
    let clip = audio::decode(path)?;
    let analysis = analysis::analyze(&clip.mono(), clip.sample_rate);
    Ok(LoadedAudio { media, clip, analysis, restoring })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let dir = std::env::temp_dir().join(format!("loopviz-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: тесты этого модуля идут в одном потоке и других переменных не трогают.
        unsafe { std::env::set_var("XDG_DATA_HOME", &dir) };
        App::boot().0
    }

    #[test]
    fn field_drafts_keep_partial_input() {
        let mut a = app();
        let bpm = a.project.source.bpm;
        let _ = a.update(Message::Draft(NumField::Bpm, "1".into()));
        assert_eq!(a.project.source.bpm, bpm, "промежуточное «1» не применяется");
        assert_eq!(a.field_text(NumField::Bpm), "1", "но остаётся в поле");
        assert!(a.field_invalid(NumField::Bpm));
        let _ = a.update(Message::Draft(NumField::Bpm, "128".into()));
        assert_eq!(a.project.source.bpm, 128.0);
        assert!(!a.field_invalid(NumField::Bpm));
        let _ = a.update(Message::Draft(NumField::Bpm, "".into()));
        let _ = a.update(Message::DraftDone(NumField::Bpm));
        assert_eq!(a.field_text(NumField::Bpm), "128", "Enter с ошибкой возвращает прежнее значение");
        let _ = a.update(Message::BpmScale(0.5));
        assert_eq!(a.project.source.bpm, 64.0);
    }

    #[test]
    fn undo_merges_slider_drags_and_redo_returns() {
        let mut a = app();
        let gap0 = a.project.layout.gap;
        for v in [0.01, 0.02, 0.03] {
            let _ = a.update(Message::Gap(v));
        }
        let _ = a.update(Message::Feather(0.2));
        let _ = a.update(Message::Undo);
        assert_eq!(a.project.layout.gap, 0.03, "первая отмена снимает только растушёвку");
        let _ = a.update(Message::Undo);
        assert_eq!(a.project.layout.gap, gap0, "протяжка ползунка — один шаг");
        let _ = a.update(Message::Redo);
        assert_eq!(a.project.layout.gap, 0.03);
        let _ = a.update(Message::Redo);
        assert_eq!(a.project.layout.feather, 0.2);
        assert!(!a.can_redo());
    }

    #[test]
    fn new_project_asks_when_dirty() {
        let mut a = app();
        let _ = a.update(Message::Rename("Мой луп".into()));
        assert!(a.dirty);
        let _ = a.update(Message::NewProject);
        assert!(matches!(a.modal, Some(Modal::Unsaved(Pending::New))));
        assert_eq!(a.project.name, "Мой луп", "до ответа ничего не меняется");
        let _ = a.update(Message::Answer(Choice::Cancel));
        assert!(a.modal.is_none());
        assert_eq!(a.project.name, "Мой луп");
        let _ = a.update(Message::NewProject);
        let _ = a.update(Message::Answer(Choice::Discard));
        assert_ne!(a.project.name, "Мой луп");
        assert!(!a.dirty);
        assert!(!a.can_undo(), "новый проект начинает историю заново");
    }

    #[test]
    fn theme_follows_system_until_chosen() {
        let mut a = app();
        a.theme_pref = ThemePref::System;
        let _ = a.update(Message::SystemTheme(iced::theme::Mode::Dark));
        assert!(a.dark() && crate::style::is_dark(), "система тёмная — интерфейс тёмный");
        let _ = a.update(Message::SystemTheme(iced::theme::Mode::Light));
        assert!(!a.dark() && !crate::style::is_dark());
        let _ = a.update(Message::CycleTheme);
        assert_eq!(a.theme_pref, ThemePref::Light);
        let _ = a.update(Message::SystemTheme(iced::theme::Mode::Dark));
        assert!(!a.dark(), "выбранная светлая не зависит от системы");
        let _ = a.update(Message::CycleTheme);
        assert!(a.dark() && a.theme_pref == ThemePref::Dark);
        let saved = std::fs::read_to_string(settings_file()).unwrap();
        assert!(saved.contains("dark"), "выбор сохраняется: {saved}");
        let _ = a.update(Message::CycleTheme);
        assert_eq!(a.theme_pref, ThemePref::System);
    }

    #[test]
    fn foreign_files_are_rejected_with_reason() {
        assert!(file_message(Path::new("/x/cover.png")).unwrap_err().contains("WAV"));
        assert!(matches!(file_message(Path::new("/x/loop.FLAC")), Ok(Message::AudioPicked(Some(_)))));
        assert!(matches!(file_message(Path::new("/x/p.loopviz")), Ok(Message::OpenFile(_))));
        assert_eq!(parse_field(NumField::Seconds, "0,5"), Some(0.5));
        assert_eq!(parse_field(NumField::Repeats, "0"), None);
    }
}
