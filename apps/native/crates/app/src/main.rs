//! LoopViz: нативное приложение на iced. Превью полного кадра, звук, MIDI, модули по слотам.

mod cli;
mod player;
mod preview;

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::widget::{button, column, container, pick_list, row, shader, text, Space};
use iced::{event, window, Element, Event, Length, Size, Subscription, Task, Theme};
use loopviz_core::analysis::{self, Analysis};
use loopviz_core::audio::{self, Clip};
use loopviz_core::layout::Slot;
use loopviz_core::midi::{self, MidiModel, MidiQuery};
use loopviz_core::timeline::{Fragment, Timeline};
use loopviz_mods::builtin::BUILTINS;
use loopviz_mods::fonts::Fonts;
use loopviz_mods::host::Manifest;
use loopviz_render::frame::FrameDraw;
use loopviz_render::scene::{SceneBuilder, SceneSpec, SlotModule};

use player::Player;
use preview::Preview;

const ASPECT: f32 = 9.0 / 16.0;
const SIDEBAR: f32 = 360.0;
const PAD: f32 = 16.0;

fn main() -> iced::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = match args.first().map(String::as_str) {
        Some("--sheet") => Some(cli::sheet(&args[1..])),
        Some("--export") => Some(cli::export_cli(&args[1..])),
        _ => None,
    };
    if let Some(result) = cli {
        if let Err(e) = result {
            eprintln!("ошибка: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    iced::application(App::boot, App::update, App::view)
        .title("LoopViz")
        .subscription(App::subscription)
        .theme(|_: &App| Theme::Light)
        .window_size((1200.0, 900.0))
        .run()
}

/// Модуль в каталоге: встроенный или из папки пользователя.
#[derive(Clone, Debug)]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    pub slot: Slot,
    pub source: Arc<str>,
}

impl std::fmt::Display for CatalogEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

impl PartialEq for CatalogEntry {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

struct LoadedAudio {
    path: PathBuf,
    clip: Clip,
    analysis: Analysis,
    took: Duration,
}

#[derive(Clone)]
enum Message {
    OpenAudio,
    OpenMidi,
    AudioPicked(Option<PathBuf>),
    MidiPicked(Option<PathBuf>),
    AudioLoaded(Arc<Result<LoadedAudio, String>>),
    Play,
    Pause,
    Stop,
    Tick,
    SelectModule(Slot, CatalogEntry),
    Window(window::Event),
    ScaleFactor(f32),
    Quit,
}

impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Message")
    }
}

struct App {
    spec: SceneSpec,
    scene: SceneBuilder,
    catalog: Vec<CatalogEntry>,
    clip: Option<Arc<Clip>>,
    player: Option<Player>,
    midi_model: Option<MidiModel>,
    audio_name: String,
    midi_name: String,
    status: String,
    frame: Option<Arc<FrameDraw>>,
    window: Size,
    scale: f32,
    fps: Fps,
}

struct Fps {
    since: Instant,
    rendered_at: u64,
    built: u32,
    build_ms: f64,
    text: String,
}

impl Fps {
    fn new() -> Fps {
        Fps { since: Instant::now(), rendered_at: preview::RENDERED.load(Ordering::Relaxed), built: 0, build_ms: 0.0, text: "—".into() }
    }
}

fn default_module(slot: Slot) -> &'static str {
    match slot {
        Slot::Hero => "builtin.hero.sky-collage",
        Slot::Midi => "builtin.midi.roll",
        Slot::Wave => "builtin.wave.mirror",
        Slot::Overlay => "builtin.overlay.text",
    }
}

impl App {
    fn boot() -> (App, Task<Message>) {
        let fonts = Arc::new(Fonts::builtin());
        let mut scene = SceneBuilder::new(fonts).expect("хост модов");
        let mut catalog = Vec::new();
        for b in BUILTINS {
            let Ok(manifest) = serde_json::from_str::<Manifest>(b.manifest) else { continue };
            match scene.inspect(b.source) {
                Ok(info) => catalog.push(CatalogEntry { id: manifest.id, name: manifest.name, slot: info.slot, source: Arc::from(b.source) }),
                Err(e) => eprintln!("[catalog] {}: {e}", b.id),
            }
        }
        let mut spec = SceneSpec::default();
        for slot in Slot::ALL {
            if let Some(e) = catalog.iter().find(|e| e.id == default_module(slot)) {
                spec.modules.insert(slot, SlotModule { id: e.id.clone(), source: e.source.clone(), params: Default::default() });
            }
        }
        let mut app = App {
            spec,
            scene,
            catalog,
            clip: None,
            player: None,
            midi_model: None,
            audio_name: "аудио не загружено".into(),
            midi_name: "MIDI не загружен".into(),
            status: "Откройте аудио (WAV/MP3) и MIDI или перетащите файлы в окно".into(),
            frame: None,
            window: Size::new(1200.0, 900.0),
            scale: 1.0,
            fps: Fps::new(),
        };
        app.rebuild();
        let mut tasks = vec![window::oldest().and_then(window::scale_factor).map(Message::ScaleFactor)];
        if let Some(secs) = std::env::var("LOOPVIZ_QUIT_AFTER").ok().and_then(|s| s.parse::<u64>().ok()) {
            tasks.push(Task::perform(tokio::time::sleep(Duration::from_secs(secs)), |_| Message::Quit));
        }
        let args: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
        for a in args {
            tasks.push(Task::done(App::message_for_file(a)));
        }
        (app, Task::batch(tasks))
    }

    fn message_for_file(path: PathBuf) -> Message {
        match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
            Some("mid") | Some("midi") => Message::MidiPicked(Some(path)),
            _ => Message::AudioPicked(Some(path)),
        }
    }

    /// Размер превью в физических пикселях: 9:16 по свободному месту окна.
    fn preview_size(&self) -> (u32, u32) {
        let w = (self.window.width - SIDEBAR - PAD * 2.0).max(90.0);
        let h = (self.window.height - PAD * 2.0).max(160.0);
        let h = h.min(w / ASPECT);
        let w = h * ASPECT;
        ((w * self.scale).round() as u32, (h * self.scale).round() as u32)
    }

    fn time(&self) -> f32 {
        self.player.as_ref().map_or(0.0, |p| p.position())
    }

    fn rebuild(&mut self) {
        let (w, h) = self.preview_size();
        let start = Instant::now();
        let frame = self.scene.build(&self.spec, self.time(), w, h);
        self.fps.build_ms += start.elapsed().as_secs_f64() * 1000.0;
        self.fps.built += 1;
        self.frame = Some(Arc::new(frame));
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::OpenAudio => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new().add_filter("аудио", &["wav", "mp3", "flac", "ogg"]).pick_file().await.map(|f| f.path().to_path_buf())
                    },
                    Message::AudioPicked,
                )
            }
            Message::OpenMidi => {
                return Task::perform(
                    async { rfd::AsyncFileDialog::new().add_filter("MIDI", &["mid", "midi"]).pick_file().await.map(|f| f.path().to_path_buf()) },
                    Message::MidiPicked,
                )
            }
            Message::AudioPicked(None) | Message::MidiPicked(None) => {}
            Message::AudioPicked(Some(path)) => {
                self.status = format!("Разбор {}…", path.display());
                return Task::perform(
                    async move { tokio::task::spawn_blocking(move || load_audio(&path)).await.unwrap_or_else(|e| Err(e.to_string())) },
                    |r| Message::AudioLoaded(Arc::new(r)),
                );
            }
            Message::AudioLoaded(result) => match Arc::try_unwrap(result) {
                Ok(Ok(loaded)) => self.set_audio(loaded),
                Ok(Err(e)) => self.status = format!("Ошибка аудио: {e}"),
                Err(_) => {}
            },
            Message::MidiPicked(Some(path)) => match midi::load(&path) {
                Ok(model) => {
                    self.midi_name = format!("{} · нот {}", file_name(&path), model.notes.len());
                    if let Some(tempo) = model.tempo {
                        self.spec.timeline.bpm = tempo;
                    }
                    self.spec.midi = Some(Arc::new(MidiQuery::new(&model, 0.0)));
                    self.midi_model = Some(model);
                }
                Err(e) => self.status = format!("Ошибка MIDI: {e}"),
            },
            Message::Play => {
                if let Some(p) = &self.player {
                    p.play();
                    self.fps = Fps::new();
                }
            }
            Message::Pause => {
                if let Some(p) = &self.player {
                    p.pause();
                }
            }
            Message::Stop => {
                if let Some(p) = &self.player {
                    p.stop();
                }
            }
            Message::Tick => self.report_fps(),
            Message::SelectModule(slot, entry) => {
                self.spec.modules.insert(slot, SlotModule { id: entry.id.clone(), source: entry.source.clone(), params: Default::default() });
            }
            Message::Window(window::Event::Resized(size)) => self.window = size,
            Message::Window(window::Event::Rescaled(s)) => self.scale = s,
            Message::Window(window::Event::FileDropped(path)) => return self.update(App::message_for_file(path)),
            Message::Window(_) => {}
            Message::ScaleFactor(s) => self.scale = s,
            Message::Quit => return iced::exit(),
        }
        self.rebuild();
        Task::none()
    }

    fn set_audio(&mut self, loaded: LoadedAudio) {
        let a = &loaded.analysis;
        self.audio_name = format!("{} · {:.2} с · {} Гц", file_name(&loaded.path), a.duration, loaded.clip.sample_rate);
        self.status = format!("Разбор занял {:.0} мс", loaded.took.as_secs_f64() * 1000.0);
        let bpm = self.midi_model.as_ref().and_then(|m| m.tempo).unwrap_or(a.bpm);
        self.spec.timeline = Timeline { bpm, fragment: Fragment { start_sec: 0.0, end_sec: a.duration }, ..Timeline::default() };
        match Player::new(&loaded.clip) {
            Ok(p) => {
                p.set_fragment(0.0, a.duration);
                // Для проверок без рук: LOOPVIZ_AUTOPLAY=1 запускает воспроизведение сразу.
                if std::env::var("LOOPVIZ_AUTOPLAY").as_deref() == Ok("1") {
                    p.play();
                }
                self.player = Some(p);
            }
            Err(e) => self.status = format!("Нет звука: {e}"),
        }
        self.spec.analysis = Some(Arc::new(loaded.analysis));
        self.clip = Some(Arc::new(loaded.clip));
    }

    fn report_fps(&mut self) {
        let elapsed = self.fps.since.elapsed();
        if elapsed < Duration::from_secs(2) {
            return;
        }
        let rendered = preview::RENDERED.load(Ordering::Relaxed) - self.fps.rendered_at;
        let secs = elapsed.as_secs_f64();
        let (w, h) = self.preview_size();
        let build = self.fps.build_ms / self.fps.built.max(1) as f64;
        self.fps.text = format!("{:.0} к/с · {w}×{h} · кадр собирается {build:.1} мс", rendered as f64 / secs);
        println!("[fps] {:.1} к/с, {w}x{h}, сборка кадра {build:.2} мс (JS + списки)", rendered as f64 / secs);
        self.fps = Fps { text: self.fps.text.clone(), ..Fps::new() };
    }

    fn playing(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.is_playing())
    }

    fn subscription(&self) -> Subscription<Message> {
        let events = event::listen_with(|e, _, _| match e {
            Event::Window(w @ (window::Event::Resized(_) | window::Event::Rescaled(_) | window::Event::FileDropped(_))) => Some(Message::Window(w)),
            _ => None,
        });
        if self.playing() {
            Subscription::batch([events, window::frames().map(|_| Message::Tick)])
        } else {
            events
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let (pw, ph) = self.preview_size();
        let preview = shader(Preview { frame: self.frame.clone() }).width(pw as f32 / self.scale).height(ph as f32 / self.scale);
        let mut slots = column![].spacing(10);
        for slot in Slot::ALL {
            let options: Vec<CatalogEntry> = self.catalog.iter().filter(|e| e.slot == slot).cloned().collect();
            let selected = self.spec.modules.get(&slot).and_then(|m| options.iter().find(|e| e.id == m.id).cloned());
            let mut block = column![text(slot.label()).size(12), pick_list(options, selected, move |e| Message::SelectModule(slot, e))].spacing(4);
            if let Some(e) = self.scene.errors.get(&slot) {
                block = block.push(text(format!("ОШИБКА: {e}")).size(11));
            }
            slots = slots.push(block);
        }
        let transport = row![
            button("ПУСК").on_press_maybe(self.player.as_ref().map(|_| Message::Play)),
            button("ПАУЗА").on_press_maybe(self.player.as_ref().map(|_| Message::Pause)),
            button("СТОП").on_press_maybe(self.player.as_ref().map(|_| Message::Stop)),
        ]
        .spacing(8);
        let side = column![
            text("LOOPVIZ").size(22),
            row![button("АУДИО").on_press(Message::OpenAudio), button("MIDI").on_press(Message::OpenMidi)].spacing(8),
            text(&self.audio_name).size(12),
            text(&self.midi_name).size(12),
            transport,
            text(format!("{:.2} с · BPM {:.1}", self.time(), self.spec.timeline.bpm)).size(12),
            slots,
            Space::new().height(Length::Fill),
            text(&self.status).size(11),
            text(format!("Превью: {}", self.fps.text)).size(11),
        ]
        .spacing(12)
        .width(SIDEBAR - 2.0 * PAD);
        row![
            container(preview).center(Length::Fill).padding(PAD).style(container::dark),
            container(side).padding(PAD).height(Length::Fill),
        ]
        .into()
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn load_audio(path: &Path) -> Result<LoadedAudio, String> {
    let start = Instant::now();
    let clip = audio::decode(path)?;
    let analysis = analysis::analyze(&clip.mono(), clip.sample_rate);
    Ok(LoadedAudio { path: path.to_path_buf(), clip, analysis, took: start.elapsed() })
}

