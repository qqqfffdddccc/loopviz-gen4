//! Чтение файлов, перетащенных в окно через нативный drag-and-drop Tauri.
//! На Linux WebKitGTK отдаёт HTML5-событие drop без файлов, поэтому там
//! включён `dragDropEnabled` (tauri.linux.conf.json): фронтенд получает пути
//! и читает файлы этой командой.

use std::fs;
use std::path::Path;

use tauri::ipc::Response;

const ALLOWED: [&str; 7] = ["wav", "mp3", "flac", "aif", "aiff", "mid", "midi"];

#[tauri::command]
pub fn read_dropped_file(path: String) -> Result<Response, String> {
    let path = Path::new(&path);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !ALLOWED.contains(&ext.as_str()) {
        return Err(format!("неподдерживаемый файл: {}", path.display()));
    }
    fs::read(path).map(Response::new).map_err(|e| format!("не удалось прочитать {}: {e}", path.display()))
}
