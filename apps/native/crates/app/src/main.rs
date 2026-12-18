//! LoopViz: нативное приложение на iced. Превью, звук, MIDI, модули, проект, экспорт.

// На Windows окно без консоли; режимы без окна (--export, --sheet) тогда пишут только в файлы.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod catalog;
mod cli;
mod grid;
mod icons;
mod player;
mod preview;
mod overlay;
mod style;
mod thumbs;
mod view;
mod waveform;
mod worker;

use app::App;

/// Идентификатор приложения: имя ярлыка, Flatpak и app_id окна на Wayland.
pub const APP_ID: &str = "io.github.qqqfffdddccc.LoopViz";

fn window_settings() -> iced::window::Settings {
    let icon = iced::window::icon::from_file_data(include_bytes!("../../../assets/icon/loopviz-256.png"), None).ok();
    #[allow(unused_mut)]
    // Размер окна для проверок вёрстки: LOOPVIZ_WINDOW=1240x720.
    let size = std::env::var("LOOPVIZ_WINDOW").ok().and_then(|s| s.split_once('x').and_then(|(w, h)| Some(iced::Size::new(w.parse().ok()?, h.parse().ok()?)))).unwrap_or(iced::Size::new(1400.0, 900.0));
    let mut settings = iced::window::Settings { size, min_size: Some(iced::Size::new(1240.0, 720.0).min(size)), icon, exit_on_close_request: false, ..Default::default() };
    #[cfg(target_os = "linux")]
    {
        settings.platform_specific.application_id = APP_ID.to_string();
    }
    settings
}

fn main() -> iced::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = match args.first().map(String::as_str) {
        Some("--sheet") => Some(cli::sheet(&args[1..])),
        Some("--export") => Some(cli::export_cli(&args[1..])),
        Some("--bench-scene") => Some(cli::bench_scene(&args[1..])),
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
        .title(|app: &App| format!("{}{} — LoopViz", app.project.name, if app.dirty { " ●" } else { "" }))
        .subscription(App::subscription)
        .theme(|_: &App| style::theme())
        .font(style::FONTS[0])
        .font(style::FONTS[1])
        .font(style::FONTS[2])
        .font(style::FONTS[3])
        .default_font(style::UI_FONT)
        .window(window_settings())
        .run()
}
