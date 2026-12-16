//! LoopViz на iced: прототип-разведка. Превью 9:16 с небом HALO SUN (wgpu), боковая панель,
//! загрузка WAV/MP3 кнопкой или перетаскиванием, ПУСК/СТОП, замер FPS в stdout раз в 2 с.
//!
//! Запуск: `cargo run --release -- [файл]`. С файлом в аргументе луп сразу играет.
//! `SPIKE_QUIT_AFTER=20` закрывает окно через 20 с (для замеров).
//! `cargo run --release -- --bench` меряет стоимость шейдера без окна (466x828 и 1080x1920).
//! `cargo run --release -- --modtest refs mods2` сравнивает моды v2 с эталонами из Tauri (см. NOTES.md).

mod analysis;
mod audio;
mod bench;
mod compose;
mod export;
mod midi;
mod modhost;
mod modtest;
mod painter;
mod shadermod;
mod show;
mod sky;
mod vpainter;

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::widget::{button, column, container, progress_bar, responsive, row, shader, slider, text, Space};
use iced::{event, window, Alignment, Element, Event, Length, Subscription, Task, Theme};

use analysis::Analysis;
use sky::{Sky, Uniforms};

const PREVIEW_ASPECT: f32 = 9.0 / 16.0;

/// Печатает только выбранный адаптер wgpu из логов iced_wgpu.
struct AdapterLog;
impl log::Log for AdapterLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.target().starts_with("iced_wgpu") && m.level() <= log::Level::Info
    }
    fn log(&self, r: &log::Record) {
        let msg = r.args().to_string();
        if msg.starts_with("Selected") {
            println!("[wgpu] {}", msg.split_whitespace().collect::<Vec<_>>().join(" "));
        }
    }
    fn flush(&self) {}
}

fn main() -> iced::Result {
    if std::env::args().nth(1).as_deref() == Some("--export") {
        let a: Vec<String> = std::env::args().collect();
        if a.len() < 5 {
            eprintln!("--export <wav> <mid> <out.mp4> [fps]");
            std::process::exit(2);
        }
        let fps = a.get(5).and_then(|v| v.parse().ok()).unwrap_or(60);
        if let Err(e) = export::run(std::path::Path::new(&a[2]), std::path::Path::new(&a[3]), std::path::Path::new(&a[4]), fps) {
            eprintln!("[export] ошибка: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--modtest") {
        let refs = std::env::args().nth(2).unwrap_or_else(|| "refs".into());
        let mods = std::env::args().nth(3).unwrap_or_else(|| "mods2".into());
        if let Err(e) = modtest::run(std::path::Path::new(&refs), std::path::Path::new(&mods)) {
            eprintln!("[modtest] ошибка: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--bench") {
        bench::run();
        return Ok(());
    }
    let _ = log::set_logger(&AdapterLog).map(|()| log::set_max_level(log::LevelFilter::Info));
    iced::application(App::boot, App::update, App::view)
        .title("LoopViz · iced spike")
        .subscription(App::subscription)
        .theme(App::theme)
        .window_size((1040.0, 860.0))
        .run()
}

struct Loaded {
    name: String,
    clip: audio::Clip,
    analysis: Analysis,
    took: Duration,
}

#[derive(Clone)]
enum Message {
    Open,
    Picked(Option<PathBuf>),
    Loaded(Arc<Result<Loaded, String>>),
    Play,
    Stop,
    React(f32),
    Glow(f32),
    Halo(f32),
    Frame,
    Window(String),
    Dropped(PathBuf),
    Quit,
}

impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Message")
    }
}

struct App {
    name: String,
    status: String,
    analysis: Option<Analysis>,
    player: Option<audio::Player>,
    /// Клип держим до создания плеера: cpal::Stream создаётся в главном потоке.
    react: f32,
    glow: f32,
    halo: f32,
    uniforms: Uniforms,
    kick: f32,
    sample: analysis::AudioSample,
    autoplay: bool,
    // Замер FPS.
    fps_window_start: Instant,
    fps_ticks: u64,
    fps_rendered_at_start: u64,
    fps_text: String,
    started: Instant,
    /// Диапазон множителя ядра солнца и максимум одновременных волн за окно замера.
    core_range: (f32, f32),
    waves_max: usize,
}

impl App {
    fn boot() -> (App, Task<Message>) {
        let mut app = App {
            name: "файл не загружен".into(),
            status: "Откройте WAV/MP3 или перетащите файл в окно".into(),
            analysis: None,
            player: None,
            react: 0.8,
            glow: 0.6,
            halo: 0.7,
            uniforms: Uniforms::default(),
            kick: 0.0,
            sample: Default::default(),
            autoplay: false,
            fps_window_start: Instant::now(),
            fps_ticks: 0,
            fps_rendered_at_start: 0,
            fps_text: "—".into(),
            started: Instant::now(),
            core_range: (f32::MAX, 0.0),
            waves_max: 0,
        };
        app.recompute();
        let backend = if std::env::var_os("WAYLAND_DISPLAY").is_some() { "wayland" } else { "x11" };
        println!("[spike] winit backend guess: {backend}");
        let mut tasks = Vec::new();
        if let Some(path) = std::env::args().nth(1) {
            app.autoplay = true;
            tasks.push(Task::done(Message::Picked(Some(PathBuf::from(path)))));
        }
        if let Some(secs) = std::env::var("SPIKE_QUIT_AFTER").ok().and_then(|s| s.parse::<u64>().ok()) {
            tasks.push(Task::perform(tokio_sleep(secs), |_| Message::Quit));
        }
        (app, Task::batch(tasks))
    }

    fn theme(&self) -> Theme {
        Theme::Light
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Open => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .add_filter("audio", &["wav", "mp3", "flac", "ogg"])
                            .pick_file()
                            .await
                            .map(|f| f.path().to_path_buf())
                    },
                    Message::Picked,
                );
            }
            Message::Dropped(path) => {
                println!("[spike] file dropped: {}", path.display());
                self.autoplay = true;
                return self.update(Message::Picked(Some(path)));
            }
            Message::Picked(None) => {}
            Message::Picked(Some(path)) => {
                self.status = format!("Разбор {}…", path.display());
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || load(path)).await.unwrap_or_else(|e| Err(e.to_string()))
                    },
                    |r| Message::Loaded(Arc::new(r)),
                );
            }
            Message::Loaded(result) => match Arc::try_unwrap(result) {
                Ok(Ok(loaded)) => {
                    self.player = None;
                    match audio::Player::new(&loaded.clip) {
                        Ok(player) => {
                            if self.autoplay {
                                player.play();
                            }
                            self.player = Some(player);
                        }
                        Err(e) => self.status = format!("Нет звука: {e}"),
                    }
                    let a = &loaded.analysis;
                    println!(
                        "[spike] loaded {}: {:.2} s, {} Hz, {} ch, bpm≈{:.1}, onsets={}, analysis {:.0} ms",
                        loaded.name,
                        a.duration,
                        loaded.clip.sample_rate,
                        loaded.clip.channels.len(),
                        a.bpm,
                        a.onsets.len(),
                        loaded.took.as_secs_f32() * 1000.0
                    );
                    self.status = format!(
                        "{:.2} с · {} Гц · BPM ≈ {:.1} · онсетов {} · разбор {:.0} мс",
                        a.duration,
                        loaded.clip.sample_rate,
                        a.bpm,
                        a.onsets.len(),
                        loaded.took.as_secs_f32() * 1000.0
                    );
                    self.name = loaded.name;
                    self.analysis = Some(loaded.analysis);
                    self.reset_fps();
                }
                Ok(Err(e)) => self.status = format!("Ошибка: {e}"),
                Err(_) => {}
            },
            Message::Play => {
                if let Some(p) = &self.player {
                    p.play();
                    self.reset_fps();
                }
            }
            Message::Stop => {
                if let Some(p) = &self.player {
                    p.stop();
                }
            }
            Message::React(v) => self.react = v,
            Message::Glow(v) => self.glow = v,
            Message::Halo(v) => self.halo = v,
            Message::Frame => {
                self.fps_ticks += 1;
                let elapsed = self.fps_window_start.elapsed();
                if elapsed >= Duration::from_secs(2) {
                    let rendered = sky::RENDERED.load(Ordering::Relaxed) - self.fps_rendered_at_start;
                    let secs = elapsed.as_secs_f32();
                    let fps = rendered as f32 / secs;
                    let (w, h) = sky::preview_size();
                    println!(
                        "[fps] t={:.1}s pos={:.2}s preview={:.1} fps (frame ticks {:.1}/s) size={}x{} px | core x{:.2}..x{:.2}, waves<={}",
                        self.started.elapsed().as_secs_f32(),
                        self.player.as_ref().map_or(0.0, |p| p.position()),
                        fps,
                        self.fps_ticks as f32 / secs,
                        w,
                        h,
                        self.core_range.0,
                        self.core_range.1,
                        self.waves_max
                    );
                    self.fps_text = format!("{fps:.1} к/с · {w}×{h}");
                    self.reset_fps();
                }
            }
            Message::Window(desc) => println!("[window] {desc}"),
            Message::Quit => return iced::exit(),
        }
        self.recompute();
        Task::none()
    }

    fn reset_fps(&mut self) {
        self.fps_window_start = Instant::now();
        self.fps_ticks = 0;
        self.fps_rendered_at_start = sky::RENDERED.load(Ordering::Relaxed);
        self.core_range = (f32::MAX, 0.0);
        self.waves_max = 0;
    }

    fn playing(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.is_playing())
    }

    /// Uniforms кадра: то же, что `update` в halo.ts (сам расчёт в `sky::halo_frame`).
    fn recompute(&mut self) {
        let t = self.player.as_ref().map_or(0.0, |p| p.position());
        let theme = sky::ember_theme();
        let (uniforms, info) = sky::halo_frame(
            self.analysis.as_ref(),
            t,
            &sky::HaloParams { react: self.react, glow: self.glow, halo: self.halo, aspect: PREVIEW_ASPECT },
            &theme,
        );
        self.uniforms = uniforms;
        self.kick = info.kick;
        self.core_range = (self.core_range.0.min(info.core_scale), self.core_range.1.max(info.core_scale));
        self.waves_max = self.waves_max.max(info.waves);
        self.sample = info.sample;
    }

    fn subscription(&self) -> Subscription<Message> {
        let events = event::listen_with(|event, _status, _id| match event {
            Event::Window(window::Event::FileDropped(path)) => Some(Message::Dropped(path)),
            Event::Window(e @ (window::Event::Resized(_) | window::Event::Focused | window::Event::Unfocused)) => {
                Some(Message::Window(format!("{e:?}")))
            }
            _ => None,
        });
        if self.playing() {
            Subscription::batch([events, window::frames().map(|_| Message::Frame)])
        } else {
            events
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let uniforms = self.uniforms;
        let preview = responsive(move |size| {
            let h = size.height.min(size.width / PREVIEW_ASPECT);
            let w = h * PREVIEW_ASPECT;
            container(shader(Sky { uniforms }).width(w).height(h)).center(Length::Fill).into()
        });

        let t = self.player.as_ref().map_or(0.0, |p| p.position());
        let labeled = |label: &'static str, value: f32, msg: fn(f32) -> Message| {
            column![
                row![text(label).size(13), Space::new().width(Length::Fill), text(format!("{value:.2}")).size(13)],
                slider(0.0..=1.0, value, msg).step(0.01_f32),
            ]
            .spacing(4)
        };
        let meters = row(self
            .sample
            .bands
            .iter()
            .map(|&b| progress_bar(0.0..=1.0, b).length(60).girth(Length::Fill).vertical().into()))
        .spacing(3)
        .height(60);

        let side = column![
            text("LoopViz · iced").size(22),
            text(&self.name).size(14),
            text(&self.status).size(12),
            row![
                button("ОТКРЫТЬ").on_press(Message::Open),
                button("ПУСК").on_press_maybe(self.player.as_ref().map(|_| Message::Play)),
                button("СТОП").on_press_maybe(self.player.as_ref().map(|_| Message::Stop)),
            ]
            .spacing(8),
            text(format!("Позиция {t:6.2} с · кик {:.2} · RMS {:.2} · онсет {:.2}", self.kick, self.sample.rms, self.sample.onset))
                .size(12),
            meters,
            labeled("РЕАКЦИЯ НА МУЗЫКУ", self.react, Message::React),
            labeled("СВЕЧЕНИЕ", self.glow, Message::Glow),
            labeled("СИЛА ГАЛО", self.halo, Message::Halo),
            text(format!("Превью: {}", self.fps_text)).size(12),
        ]
        .spacing(14)
        .width(320)
        .align_x(Alignment::Start);

        row![
            container(preview).width(Length::Fill).height(Length::Fill).padding(16).style(container::dark),
            container(side).padding(20).height(Length::Fill),
        ]
        .into()
    }
}

async fn tokio_sleep(secs: u64) {
    tokio::time::sleep(Duration::from_secs(secs)).await;
}

fn load(path: PathBuf) -> Result<Loaded, String> {
    let start = Instant::now();
    let clip = audio::decode(&path)?;
    let mono = clip.mono();
    let analysis = analysis::analyze(&mono, clip.sample_rate);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(Loaded { name, clip, analysis, took: start.elapsed() })
}
