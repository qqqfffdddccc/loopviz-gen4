use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;
use tauri::{AppHandle, Manager};

const ENV_AUTOTEST: &str = "LOOPVIZ_AUTOTEST_MODS";
const MANIFEST_FILE: &str = "manifest.json";
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModFolder {
    path: String,
    origin: &'static str,
    manifest: Option<serde_json::Value>,
    error: Option<String>,
}

/// Папка данных пользователя: `~/.local/share` на Linux, `~/Library/Application Support` на macOS, `%APPDATA%` на Windows.
fn user_mods_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let base = app.path().data_dir().map_err(|e| format!("не удалось определить папку данных пользователя: {e}"))?;
    Ok(base.join("LoopViz").join("mods"))
}

/// Папка `mods/` репозитория: только в dev-сборке, путь известен на этапе компиляции.
fn repo_mods_dir() -> Option<PathBuf> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("..").join("mods");
    dir.canonicalize().ok().filter(|path| path.is_dir())
}

fn read_limited(path: &Path, limit: u64) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|e| format!("не удалось прочитать {}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{} не файл", path.display()));
    }
    if meta.len() > limit {
        return Err(format!("{} больше {} КБ", path.display(), limit / 1024));
    }
    fs::read_to_string(path).map_err(|e| format!("не удалось прочитать {}: {e}", path.display()))
}

fn describe_folder(path: &Path, origin: &'static str) -> ModFolder {
    let manifest_path = path.join(MANIFEST_FILE);
    let parsed = read_limited(&manifest_path, MAX_MANIFEST_BYTES).and_then(|text| {
        serde_json::from_str::<serde_json::Value>(&text).map_err(|e| format!("manifest.json не разобран: {e}"))
    });
    let (manifest, error) = match parsed {
        Ok(value) => (Some(value), None),
        Err(message) => (None, Some(message)),
    };
    ModFolder { path: path.display().to_string(), origin, manifest, error }
}

/// Подпапки каталога по алфавиту; скрытые и не-папки пропускаются.
fn scan_dir(dir: &Path, origin: &'static str) -> Vec<ModFolder> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut folders: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .filter(|path| path.file_name().and_then(|name| name.to_str()).is_some_and(|name| !name.starts_with('.')))
        .collect();
    folders.sort();
    folders.iter().map(|path| describe_folder(path, origin)).collect()
}

/// Файл внутри папки мода. Обе стороны канонизируются, поэтому `..` и симлинки наружу отвергаются.
fn resolve_inside(mod_path: &str, rel_path: &str) -> Result<PathBuf, String> {
    let root = Path::new(mod_path).canonicalize().map_err(|e| format!("папка мода недоступна: {e}"))?;
    let target = root.join(rel_path).canonicalize().map_err(|e| format!("файл {rel_path} недоступен: {e}"))?;
    if target.starts_with(&root) {
        Ok(target)
    } else {
        Err(format!("путь {rel_path} выходит за пределы папки мода"))
    }
}

/// Мод можно читать только из известных каталогов модов, а не из произвольного места диска.
fn is_known_mod_folder(app: &AppHandle, mod_path: &str) -> Result<(), String> {
    let candidate = Path::new(mod_path).canonicalize().map_err(|e| format!("папка мода недоступна: {e}"))?;
    let parent = candidate.parent().ok_or("у папки мода нет родителя")?;
    let mut roots = vec![user_mods_dir(app)?];
    roots.extend(repo_mods_dir());
    let known = roots.iter().filter_map(|root| root.canonicalize().ok()).any(|root| root == parent);
    if known {
        Ok(())
    } else {
        Err("папка не лежит в каталоге модов".to_string())
    }
}

#[tauri::command]
pub fn mods_dir(app: AppHandle) -> Result<String, String> {
    let dir = user_mods_dir(&app)?;
    fs::create_dir_all(&dir).map_err(|e| format!("не удалось создать {}: {e}", dir.display()))?;
    Ok(dir.display().to_string())
}

#[tauri::command]
pub fn list_mods(app: AppHandle) -> Result<Vec<ModFolder>, String> {
    let user = user_mods_dir(&app)?;
    fs::create_dir_all(&user).map_err(|e| format!("не удалось создать {}: {e}", user.display()))?;
    let mut folders = scan_dir(&user, "user");
    if let Some(repo) = repo_mods_dir() {
        folders.extend(scan_dir(&repo, "repo"));
    }
    Ok(folders)
}

#[tauri::command]
pub fn read_mod_file(app: AppHandle, mod_path: String, rel_path: String) -> Result<String, String> {
    is_known_mod_folder(&app, &mod_path)?;
    let target = resolve_inside(&mod_path, &rel_path)?;
    read_limited(&target, MAX_FILE_BYTES)
}

#[tauri::command]
pub fn reveal_mods_dir(app: AppHandle) -> Result<(), String> {
    let dir = mods_dir(app)?;
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let status = Command::new(opener).arg(&dir).status().map_err(|e| format!("{opener}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("open завершился с кодом {status}"))
    }
}

const MAX_INSTALL_FILES: usize = 256;
const MAX_INSTALL_BYTES: u64 = 32 * 1024 * 1024;
const MAX_INSTALL_DEPTH: usize = 8;

#[derive(Debug, Serialize, PartialEq)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum InstallOutcome {
    /// Мод скопирован в папку модов.
    Installed { id: String, name: String },
    /// Мод с таким id уже установлен: ничего не скопировано, интерфейс спросит, заменить ли его.
    Exists { id: String, name: String },
}

/// То же правило, что `MOD_ID_PATTERN` в движке: строчные латинские буквы, цифры и дефис, 2-48 символов.
fn valid_mod_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    (2..=48).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes.iter().all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || *b == b'-')
}

/// id и название из manifest.json исходной папки. Полную проверку манифеста делает загрузчик после копирования.
fn read_install_manifest(source: &Path) -> Result<(String, String), String> {
    let text = read_limited(&source.join(MANIFEST_FILE), MAX_MANIFEST_BYTES)
        .map_err(|_| "в выбранной папке нет manifest.json: это не папка мода".to_string())?;
    let manifest: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("manifest.json не разобран: {e}"))?;
    let id = manifest.get("id").and_then(|v| v.as_str()).ok_or("в manifest.json нет строки id")?;
    if !valid_mod_id(id) {
        return Err(format!("id «{id}» не подходит: нужны строчные латинские буквы, цифры и дефис, 2-48 символов"));
    }
    let name = manifest.get("name").and_then(|v| v.as_str()).filter(|n| !n.is_empty()).unwrap_or(id);
    Ok((id.to_string(), name.to_string()))
}

/// Файлы мода относительно его корня. Скрытые пропускаются; ссылки и превышение лимитов отклоняют установку целиком.
fn collect_mod_files(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let mut total = 0u64;
    let mut stack = vec![(PathBuf::new(), 0usize)];
    while let Some((rel, depth)) = stack.pop() {
        let dir = root.join(&rel);
        let mut entries: Vec<_> = fs::read_dir(&dir)
            .map_err(|e| format!("не удалось прочитать {}: {e}", dir.display()))?
            .filter_map(Result::ok)
            .collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                return Err(format!("имя файла в {} не в UTF-8", dir.display()));
            };
            if name_str.starts_with('.') {
                continue;
            }
            let kind = entry.file_type().map_err(|e| format!("{name_str}: {e}"))?;
            let child = rel.join(&name);
            if kind.is_symlink() {
                return Err(format!("{} это ссылка; в моде должны лежать обычные файлы", child.display()));
            }
            if kind.is_dir() {
                if depth + 1 > MAX_INSTALL_DEPTH {
                    return Err(format!("вложенность папок в моде больше {MAX_INSTALL_DEPTH}"));
                }
                stack.push((child, depth + 1));
            } else if kind.is_file() {
                let len = entry.metadata().map_err(|e| format!("{name_str}: {e}"))?.len();
                if len > MAX_FILE_BYTES {
                    return Err(format!("{} больше {} МБ", child.display(), MAX_FILE_BYTES / 1024 / 1024));
                }
                total += len;
                files.push(child);
                if files.len() > MAX_INSTALL_FILES {
                    return Err(format!("в моде больше {MAX_INSTALL_FILES} файлов"));
                }
                if total > MAX_INSTALL_BYTES {
                    return Err(format!("мод больше {} МБ", MAX_INSTALL_BYTES / 1024 / 1024));
                }
            }
        }
    }
    Ok(files)
}

/// Копирует папку мода в `user_dir/<id>`. Сначала во временную скрытую папку (сканер её пропускает),
/// затем переименованием, чтобы наполовину скопированный мод не попал в список.
fn install_into(user_dir: &Path, source: &Path, replace: bool) -> Result<InstallOutcome, String> {
    let source = source.canonicalize().map_err(|e| format!("папка мода недоступна: {e}"))?;
    if !source.is_dir() {
        return Err("нужно выбрать папку мода, а не файл".to_string());
    }
    fs::create_dir_all(user_dir).map_err(|e| format!("не удалось создать {}: {e}", user_dir.display()))?;
    let user_dir = user_dir.canonicalize().map_err(|e| format!("папка модов недоступна: {e}"))?;
    if source.starts_with(&user_dir) {
        return Err("эта папка уже лежит в папке модов: нажмите «ПЕРЕЗАГРУЗИТЬ»".to_string());
    }
    if user_dir.starts_with(&source) {
        return Err("внутри выбранной папки лежит сама папка модов: выберите папку одного мода".to_string());
    }

    let (id, name) = read_install_manifest(&source)?;
    let target = user_dir.join(&id);
    if target.exists() && !replace {
        return Ok(InstallOutcome::Exists { id, name });
    }
    let files = collect_mod_files(&source)?;

    let staging = user_dir.join(format!(".install-{id}"));
    let _ = fs::remove_dir_all(&staging);
    let copy = || -> Result<(), String> {
        for rel in &files {
            let to = staging.join(rel);
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("не удалось создать {}: {e}", parent.display()))?;
            }
            fs::copy(source.join(rel), &to).map_err(|e| format!("не удалось скопировать {}: {e}", rel.display()))?;
        }
        if target.exists() {
            fs::remove_dir_all(&target).map_err(|e| format!("не удалось убрать прежнюю версию мода: {e}"))?;
        }
        fs::rename(&staging, &target).map_err(|e| format!("не удалось перенести мод в папку модов: {e}"))
    };
    if let Err(error) = copy() {
        let _ = fs::remove_dir_all(&staging);
        return Err(error);
    }
    Ok(InstallOutcome::Installed { id, name })
}

#[tauri::command]
pub fn install_mod(app: AppHandle, source: String, replace: bool) -> Result<InstallOutcome, String> {
    install_into(&user_mods_dir(&app)?, Path::new(&source), replace)
}

fn autotest_enabled() -> bool {
    env::var(ENV_AUTOTEST).is_ok_and(|value| value == "1")
}

/// Автотест модов включается только переменной LOOPVIZ_AUTOTEST_MODS=1; без неё три команды ниже отказывают.
#[tauri::command]
pub fn mods_autotest_enabled() -> bool {
    autotest_enabled()
}

#[tauri::command]
pub fn mods_autotest_log(message: String) -> Result<(), String> {
    if !autotest_enabled() {
        return Err("автотест модов выключен".to_string());
    }
    let mut out = std::io::stdout().lock();
    writeln!(out, "[autotest-mods] {message}").map_err(|e| e.to_string())?;
    out.flush().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn mods_autotest_exit(app: AppHandle, code: i32) -> Result<(), String> {
    if !autotest_enabled() {
        return Err("автотест модов выключен".to_string());
    }
    app.exit(code);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("loopviz-mods-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn reads_files_inside_the_mod_folder() {
        let root = temp_dir("inside");
        fs::create_dir_all(root.join("sub")).expect("mkdir");
        fs::write(root.join("sub").join("index.js"), "export default 1").expect("write");
        let path = resolve_inside(root.to_str().expect("utf8"), "sub/index.js").expect("resolve");
        assert!(path.ends_with("sub/index.js"));
    }

    #[test]
    fn rejects_parent_traversal() {
        let root = temp_dir("traversal");
        let mod_dir = root.join("mod");
        fs::create_dir_all(&mod_dir).expect("mkdir");
        fs::write(root.join("secret.txt"), "secret").expect("write");
        let error = resolve_inside(mod_dir.to_str().expect("utf8"), "../secret.txt").expect_err("must fail");
        assert!(error.contains("за пределы"));
    }

    #[test]
    fn rejects_absolute_paths_and_missing_files() {
        let root = temp_dir("absolute");
        fs::write(root.join("a.js"), "x").expect("write");
        let outside = temp_dir("absolute-outside").join("b.js");
        fs::write(&outside, "x").expect("write");
        let mod_path = root.to_str().expect("utf8");
        assert!(resolve_inside(mod_path, outside.to_str().expect("utf8")).is_err());
        assert!(resolve_inside(mod_path, "missing.js").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks_pointing_outside() {
        let root = temp_dir("symlink");
        let mod_dir = root.join("mod");
        fs::create_dir_all(&mod_dir).expect("mkdir");
        fs::write(root.join("secret.txt"), "secret").expect("write");
        std::os::unix::fs::symlink(root.join("secret.txt"), mod_dir.join("link.js")).expect("symlink");
        assert!(resolve_inside(mod_dir.to_str().expect("utf8"), "link.js").is_err());
    }

    #[test]
    fn scan_reports_manifest_problems_per_folder() {
        let root = temp_dir("scan");
        let good = root.join("good");
        let broken = root.join("broken");
        let empty = root.join("empty");
        for dir in [&good, &broken, &empty, &root.join(".hidden")] {
            fs::create_dir_all(dir).expect("mkdir");
        }
        fs::write(good.join("manifest.json"), r#"{"id":"good"}"#).expect("write");
        fs::write(broken.join("manifest.json"), "{ not json").expect("write");
        fs::write(root.join("loose-file.txt"), "x").expect("write");

        let folders = scan_dir(&root, "user");
        let names: Vec<&str> = folders.iter().filter_map(|f| f.path.rsplit('/').next()).collect();
        assert_eq!(names, vec!["broken", "empty", "good"]);
        assert!(folders[0].error.as_deref().is_some_and(|e| e.contains("не разобран")));
        assert!(folders[1].error.is_some());
        assert!(folders[2].manifest.is_some() && folders[2].error.is_none());
    }

    fn write_mod(dir: &Path, id: &str, body: &str) {
        fs::create_dir_all(dir).expect("mkdir");
        fs::write(dir.join("manifest.json"), format!(r#"{{"id":"{id}","name":"Test {id}"}}"#)).expect("write");
        fs::write(dir.join("index.js"), body).expect("write");
    }

    #[test]
    fn mod_id_rule_matches_the_engine() {
        for ok in ["ab", "kick-tunnel", "a1", "0x-mod"] {
            assert!(valid_mod_id(ok), "{ok}");
        }
        for bad in ["a", "-ab", "Kick", "my_mod", "мод", "../x", &"a".repeat(49)] {
            assert!(!valid_mod_id(bad), "{bad}");
        }
    }

    #[test]
    fn install_copies_the_mod_under_its_id() {
        let root = temp_dir("install");
        let source = root.join("downloads").join("some-folder-name");
        write_mod(&source, "kick-tunnel", "export default 1");
        fs::create_dir_all(source.join("assets")).expect("mkdir");
        fs::write(source.join("assets").join("a.png"), b"png").expect("write");
        fs::write(source.join(".DS_Store"), b"junk").expect("write");
        let user = root.join("mods");

        let outcome = install_into(&user, &source, false).expect("install");
        assert_eq!(outcome, InstallOutcome::Installed { id: "kick-tunnel".into(), name: "Test kick-tunnel".into() });
        let target = user.join("kick-tunnel");
        assert_eq!(fs::read_to_string(target.join("index.js")).expect("read"), "export default 1");
        assert!(target.join("assets").join("a.png").is_file());
        assert!(!target.join(".DS_Store").exists());
        assert!(!user.join(".install-kick-tunnel").exists());
    }

    #[test]
    fn install_asks_before_replacing_and_replaces_on_request() {
        let root = temp_dir("replace");
        let user = root.join("mods");
        let v1 = root.join("v1");
        let v2 = root.join("v2");
        write_mod(&v1, "pulse", "v1");
        write_mod(&v2, "pulse", "v2");
        fs::write(v1.join("old-only.js"), "x").expect("write");

        install_into(&user, &v1, false).expect("first install");
        let outcome = install_into(&user, &v2, false).expect("second install");
        assert!(matches!(outcome, InstallOutcome::Exists { ref id, .. } if id == "pulse"));
        assert_eq!(fs::read_to_string(user.join("pulse").join("index.js")).expect("read"), "v1");

        install_into(&user, &v2, true).expect("replace");
        assert_eq!(fs::read_to_string(user.join("pulse").join("index.js")).expect("read"), "v2");
        assert!(!user.join("pulse").join("old-only.js").exists(), "замена не оставляет файлов старой версии");
    }

    #[test]
    fn install_rejects_folders_that_are_not_mods() {
        let root = temp_dir("reject");
        let user = root.join("mods");
        let empty = root.join("empty");
        fs::create_dir_all(&empty).expect("mkdir");
        assert!(install_into(&user, &empty, false).expect_err("no manifest").contains("manifest.json"));

        let bad_id = root.join("bad-id");
        write_mod(&bad_id, "../evil", "x");
        assert!(install_into(&user, &bad_id, false).expect_err("bad id").contains("не подходит"));

        let file = root.join("file.js");
        fs::write(&file, "x").expect("write");
        assert!(install_into(&user, &file, false).is_err());

        let inside = user.join("already");
        write_mod(&inside, "already", "x");
        assert!(install_into(&user, &inside, false).expect_err("inside").contains("ПЕРЕЗАГРУЗИТЬ"));
        assert!(install_into(&user, &root, false).expect_err("parent").contains("папка модов"));
    }

    #[cfg(unix)]
    #[test]
    fn install_refuses_symlinks_and_leaves_nothing_behind() {
        let root = temp_dir("install-symlink");
        let user = root.join("mods");
        let source = root.join("src");
        write_mod(&source, "linked", "x");
        fs::write(root.join("secret.txt"), "secret").expect("write");
        std::os::unix::fs::symlink(root.join("secret.txt"), source.join("leak.js")).expect("symlink");

        assert!(install_into(&user, &source, false).expect_err("symlink").contains("ссылка"));
        assert!(!user.join("linked").exists());
        assert!(!user.join(".install-linked").exists());
    }

    #[test]
    fn oversized_files_are_refused() {
        let root = temp_dir("size");
        let file = root.join("big.js");
        fs::write(&file, vec![b'a'; 2048]).expect("write");
        assert!(read_limited(&file, 1024).is_err());
        assert!(read_limited(&file, 4096).is_ok());
    }
}
