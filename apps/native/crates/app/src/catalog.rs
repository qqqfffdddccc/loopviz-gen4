//! Каталог модулей: встроенные (вшиты в программу) и моды пользователя из папки данных.
//! Мод — папка с `manifest.json` и entry-файлом. Каталог читается при запуске и по кнопке «ПЕРЕЗАГРУЗИТЬ».

use std::path::{Path, PathBuf};
use std::sync::Arc;

use loopviz_core::layout::Slot;
use loopviz_core::project::data_dir;
use loopviz_mods::builtin::BUILTINS;
use loopviz_mods::host::{Manifest, API_VERSION};
use loopviz_render::scene::SceneBuilder;

#[derive(Clone, Debug)]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    pub slot: Slot,
    pub source: Arc<str>,
    pub builtin: bool,
    pub hidden: bool,
    pub description: String,
    /// Схема параметров (для инспектора) в порядке объявления.
    pub params: serde_json::Value,
    pub version: String,
    /// Папка мода пользователя.
    pub dir: Option<PathBuf>,
}

impl std::fmt::Display for CatalogEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.builtin { f.write_str(&self.name) } else { write!(f, "{} · мод", self.name) }
    }
}

impl PartialEq for CatalogEntry {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

/// Мод пользователя, который не загрузился.
#[derive(Clone, Debug)]
pub struct ModProblem {
    pub folder: String,
    pub error: String,
}

pub fn mods_dir() -> PathBuf {
    data_dir().join("mods")
}

#[derive(serde::Deserialize)]
struct Extra {
    #[serde(default)]
    hidden: bool,
}

const MAX_MANIFEST: u64 = 64 << 10;
const MAX_ENTRY: u64 = 8 << 20;

fn read_mod(dir: &Path, scene: &mut SceneBuilder) -> Result<CatalogEntry, String> {
    let manifest_path = dir.join("manifest.json");
    let meta = std::fs::metadata(&manifest_path).map_err(|_| "нет manifest.json".to_string())?;
    if meta.len() > MAX_MANIFEST {
        return Err("manifest.json больше 64 КБ".into());
    }
    let text = std::fs::read_to_string(&manifest_path).map_err(|e| e.to_string())?;
    let manifest: Manifest = serde_json::from_str(&text).map_err(|e| format!("manifest.json: {e}"))?;
    if manifest.api_version != API_VERSION {
        return Err(format!("apiVersion {} не поддерживается (нужна {API_VERSION})", manifest.api_version));
    }
    if manifest.entry.contains("..") || Path::new(&manifest.entry).is_absolute() {
        return Err("entry должен лежать внутри папки мода".into());
    }
    let entry = dir.join(&manifest.entry);
    if std::fs::metadata(&entry).map_err(|_| format!("нет файла {}", manifest.entry))?.len() > MAX_ENTRY {
        return Err("entry-файл больше 8 МБ".into());
    }
    let source = std::fs::read_to_string(&entry).map_err(|e| e.to_string())?;
    let info = scene.inspect(&source)?;
    Ok(CatalogEntry {
        id: format!("mod.{}", manifest.id),
        name: manifest.name,
        slot: info.slot,
        source: Arc::from(source),
        builtin: false,
        hidden: false,
        description: manifest.description.unwrap_or_default(),
        params: info.params,
        version: manifest.version.clone(),
        dir: Some(dir.to_path_buf()),
    })
}

/// Встроенные модули и моды пользователя. Ошибки модов не мешают остальным.
pub fn load(scene: &mut SceneBuilder) -> (Vec<CatalogEntry>, Vec<ModProblem>) {
    let mut entries = Vec::new();
    let mut problems = Vec::new();
    for b in BUILTINS {
        let Ok(manifest) = serde_json::from_str::<Manifest>(b.manifest) else { continue };
        let extra: Extra = serde_json::from_str(b.manifest).unwrap_or(Extra { hidden: false });
        match scene.inspect(b.source) {
            Ok(info) => entries.push(CatalogEntry {
                id: manifest.id,
                name: manifest.name,
                slot: info.slot,
                source: Arc::from(b.source),
                builtin: true,
                hidden: extra.hidden,
                description: manifest.description.unwrap_or_default(),
                params: info.params,
                version: manifest.version.clone(),
                dir: None,
            }),
            Err(e) => problems.push(ModProblem { folder: b.id.into(), error: e }),
        }
    }
    let dir = mods_dir();
    if let Ok(read) = std::fs::read_dir(&dir) {
        let mut dirs: Vec<PathBuf> = read.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        for d in dirs {
            let folder = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if folder.starts_with('.') {
                continue;
            }
            match read_mod(&d, scene) {
                Ok(e) if entries.iter().any(|x| x.id == e.id) => problems.push(ModProblem { folder, error: format!("мод с id «{}» уже загружен", e.id) }),
                Ok(e) => entries.push(e),
                Err(error) => problems.push(ModProblem { folder, error }),
            }
        }
    }
    (entries, problems)
}

/// Копирует папку мода в папку модов пользователя под именем из id манифеста.
/// Копирование идёт во временную папку и переименовывается в конце; ограничения как в Tauri-версии.
pub fn install(source: &Path, replace: bool) -> Result<String, String> {
    let manifest: Manifest = serde_json::from_str(&std::fs::read_to_string(source.join("manifest.json")).map_err(|_| "в папке нет manifest.json".to_string())?)
        .map_err(|e| format!("manifest.json: {e}"))?;
    let id = manifest.id.clone();
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.') {
        return Err("id мода может содержать только латиницу, цифры, точку, дефис и подчёркивание".into());
    }
    let root = mods_dir();
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let target = root.join(&id);
    if target.exists() && !replace {
        return Err(format!("EXISTS:{id}"));
    }
    let tmp = root.join(format!(".install-{id}"));
    let _ = std::fs::remove_dir_all(&tmp);
    let (mut files, mut bytes) = (0usize, 0u64);
    fn copy(src: &Path, dst: &Path, depth: usize, files: &mut usize, bytes: &mut u64) -> Result<(), String> {
        if depth > 8 {
            return Err("вложенность папок больше 8".into());
        }
        std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
        for e in std::fs::read_dir(src).map_err(|e| e.to_string())? {
            let e = e.map_err(|e| e.to_string())?;
            let name = e.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            let ty = e.file_type().map_err(|e| e.to_string())?;
            if ty.is_symlink() {
                return Err("в папке мода есть символическая ссылка".into());
            }
            if ty.is_dir() {
                copy(&e.path(), &dst.join(&name), depth + 1, files, bytes)?;
            } else {
                let len = e.metadata().map_err(|e| e.to_string())?.len();
                *files += 1;
                *bytes += len;
                if len > 8 << 20 || *files > 256 || *bytes > 32 << 20 {
                    return Err("мод слишком большой (лимиты: файл 8 МБ, 256 файлов, всего 32 МБ)".into());
                }
                std::fs::copy(e.path(), dst.join(&name)).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
    if let Err(e) = copy(source, &tmp, 0, &mut files, &mut bytes) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(|e| e.to_string())?;
    }
    std::fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
    Ok(id)
}

/// Открывает файл или папку программой системы по умолчанию.
pub fn open_path(path: &Path) {
    let cmd = if cfg!(target_os = "macos") { "open" } else if cfg!(windows) { "explorer" } else { "xdg-open" };
    let _ = std::process::Command::new(cmd).arg(path).spawn();
}

/// Открывает папку в файловом менеджере системы.
pub fn reveal(path: &Path) {
    let _ = std::fs::create_dir_all(path);
    open_path(path);
}

/// Показывает файл в его папке, выделенным, где система это умеет.
pub fn reveal_file(file: &Path) {
    use std::process::Command;
    if cfg!(target_os = "macos") {
        let _ = Command::new("open").arg("-R").arg(file).spawn();
        return;
    }
    if cfg!(windows) {
        let _ = Command::new("explorer").arg(format!("/select,{}", file.display())).spawn();
        return;
    }
    // Linux: интерфейс FileManager1 есть у Dolphin, Nautilus, Nemo, Thunar; без него открывается папка.
    let uri = format!("file://{}", file.display());
    let shown = Command::new("dbus-send")
        .args(["--session", "--print-reply", "--dest=org.freedesktop.FileManager1", "--type=method_call", "/org/freedesktop/FileManager1", "org.freedesktop.FileManager1.ShowItems"])
        .arg(format!("array:string:{uri}"))
        .arg("string:")
        .status()
        .is_ok_and(|s| s.success());
    if !shown {
        if let Some(dir) = file.parent() {
            open_path(dir);
        }
    }
}

/// Удаляет папку мода пользователя. Удаляются только папки внутри папки модов.
pub fn remove(dir: &Path) -> Result<(), String> {
    let root = mods_dir().canonicalize().map_err(|e| e.to_string())?;
    let target = dir.canonicalize().map_err(|e| e.to_string())?;
    if target.parent() != Some(root.as_path()) {
        return Err("папка не из папки модов".into());
    }
    std::fs::remove_dir_all(&target).map_err(|e| e.to_string())
}

/// Отпечаток папки модов: меняется, когда в ней что-то добавили, удалили или сохранили.
pub fn signature() -> u64 {
    fn walk(dir: &Path, depth: usize, acc: &mut u64) {
        let Ok(read) = std::fs::read_dir(dir) else { return };
        for e in read.filter_map(Result::ok) {
            let Ok(meta) = e.metadata() else { continue };
            let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64);
            let name = e.file_name();
            let h = name.to_string_lossy().bytes().fold(1469598103934665603u64, |h, b| (h ^ b as u64).wrapping_mul(1099511628211));
            *acc = acc.wrapping_add(h ^ mtime.rotate_left(17) ^ meta.len());
            if meta.is_dir() && depth < 3 {
                walk(&e.path(), depth + 1, acc);
            }
        }
    }
    let mut acc = 0u64;
    walk(&mods_dir(), 0, &mut acc);
    acc
}
