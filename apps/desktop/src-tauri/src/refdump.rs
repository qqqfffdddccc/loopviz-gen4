//! Спайк spike/iced: запись эталонных кадров модулей. Включается только переменной LOOPVIZ_REFDUMP=<папка>;
//! без неё команды отказывают. Пишет только в эту папку и только файлы с простыми именами.

use std::env;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

use tauri::ipc::{InvokeBody, Request};
use tauri::AppHandle;

const ENV_DIR: &str = "LOOPVIZ_REFDUMP";

fn dir() -> Option<PathBuf> {
    env::var_os(ENV_DIR).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() < 128
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
        && !name.starts_with('.')
}

#[tauri::command]
pub fn refdump_dir() -> Option<String> {
    dir().map(|d| d.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn refdump_write(request: Request<'_>) -> Result<(), String> {
    let dir = dir().ok_or("refdump выключен")?;
    let name = request
        .headers()
        .get("x-name")
        .and_then(|v| v.to_str().ok())
        .ok_or("нет заголовка x-name")?
        .to_string();
    if !safe_name(&name) {
        return Err(format!("недопустимое имя файла: {name}"));
    }
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("ожидались сырые байты".to_string());
    };
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    fs::write(dir.join(&name), bytes).map_err(|e| format!("{name}: {e}"))
}

#[tauri::command]
pub fn refdump_log(message: String) -> Result<(), String> {
    dir().ok_or("refdump выключен")?;
    let mut out = std::io::stdout().lock();
    writeln!(out, "[refdump] {message}").map_err(|e| e.to_string())?;
    out.flush().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn refdump_exit(app: AppHandle, code: i32) -> Result<(), String> {
    dir().ok_or("refdump выключен")?;
    app.exit(code);
    Ok(())
}
