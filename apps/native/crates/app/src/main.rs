//! LoopViz: нативное приложение на iced. Превью, звук, MIDI, модули, проект, экспорт.

mod app;
mod catalog;
mod cli;
mod player;
mod preview;
mod style;
mod view;
mod waveform;
mod worker;

use app::App;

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
        .font(style::FONT_REGULAR)
        .font(style::FONT_BOLD)
        .default_font(style::UI_FONT)
        .window_size((1400.0, 900.0))
        .run()
}
