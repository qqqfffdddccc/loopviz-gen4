//! Проект: всё, что сохраняется в файл `.loopviz` (JSON). Тяжёлые данные (звук, разбор) в проект не входят:
//! медиа хранится в кеше приложения по хешу содержимого, проект ссылается на хеш.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::layout::{Layout, Slot, DEFAULT_FEATHER};
use crate::post::PostSettings;
use crate::theme::ThemeSettings;
use crate::timeline::{Duration, Fragment, Timeline};

pub const FORMAT: &str = "loopviz-project";
pub const VERSION: u32 = 2;
pub const EXTENSION: &str = "loopviz";
pub const DEFAULT_NAME: &str = "БЕЗ НАЗВАНИЯ";

/// Копия файла в кеше медиа: `<hash>.<ext>`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MediaRef {
    /// Исходное имя файла (для интерфейса).
    pub name: String,
    pub hash: String,
    pub ext: String,
    pub size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Media {
    pub audio: Option<MediaRef>,
    pub midi: Option<MediaRef>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Source {
    pub bpm: f32,
    pub beats_per_bar: u32,
    /// Темп взят из MIDI-файла.
    pub bpm_from_midi: bool,
    pub midi_offset_ms: f32,
    /// Выбранные дорожки MIDI; None — все.
    pub selected_tracks: Option<Vec<u16>>,
}

impl Default for Source {
    fn default() -> Self {
        Source { bpm: 120.0, beats_per_bar: 4, bpm_from_midi: false, midi_offset_ms: 0.0, selected_tracks: None }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ProjectTimeline {
    pub fragment: Fragment,
    pub snap: bool,
    pub duration: Duration,
}

impl Default for ProjectTimeline {
    fn default() -> Self {
        let tl = Timeline::default();
        ProjectTimeline { fragment: tl.fragment, snap: tl.snap_to_bars, duration: tl.duration }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Modules {
    /// Выбранный мод по слоту.
    pub selected: BTreeMap<String, Option<String>>,
    /// Параметры по слоту и id мода: при возврате к моду его настройки сохраняются.
    pub params: BTreeMap<String, BTreeMap<String, serde_json::Map<String, serde_json::Value>>>,
}

impl Modules {
    pub fn selected(&self, slot: Slot) -> Option<&str> {
        self.selected.get(slot.id()).and_then(|v| v.as_deref())
    }

    pub fn select(&mut self, slot: Slot, id: Option<String>) {
        self.selected.insert(slot.id().into(), id);
    }

    pub fn params(&self, slot: Slot, id: &str) -> serde_json::Map<String, serde_json::Value> {
        self.params.get(slot.id()).and_then(|m| m.get(id)).cloned().unwrap_or_default()
    }

    pub fn set_param(&mut self, slot: Slot, id: &str, key: &str, value: serde_json::Value) {
        self.params.entry(slot.id().into()).or_default().entry(id.into()).or_default().insert(key.into(), value);
    }

    pub fn reset_params(&mut self, slot: Slot, id: &str) {
        if let Some(m) = self.params.get_mut(slot.id()) {
            m.remove(id);
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ProjectLayout {
    pub layout: Layout,
    /// Отступ между зонами, доля высоты кадра.
    pub gap: f32,
    pub feather: f32,
}

impl Default for ProjectLayout {
    fn default() -> Self {
        ProjectLayout { layout: Layout::default(), gap: 0.0, feather: DEFAULT_FEATHER }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Resolution {
    #[serde(rename = "1080p")]
    Hd,
    #[serde(rename = "4k")]
    Uhd,
}

impl Resolution {
    pub fn size(self) -> (u32, u32) {
        match self {
            Resolution::Hd => (1080, 1920),
            Resolution::Uhd => (2160, 3840),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Resolution::Hd => "1080×1920",
            Resolution::Uhd => "2160×3840",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ExportSettings {
    pub resolution: Resolution,
    pub fps: u32,
    /// "h264" | "hevc"
    pub codec: String,
    pub file_name: String,
}

impl Default for ExportSettings {
    fn default() -> Self {
        ExportSettings { resolution: Resolution::Hd, fps: 60, codec: "h264".into(), file_name: String::new() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Project {
    pub format: String,
    pub version: u32,
    pub name: String,
    #[serde(default)]
    pub media: Media,
    #[serde(default)]
    pub source: Source,
    #[serde(default)]
    pub timeline: ProjectTimeline,
    #[serde(default)]
    pub modules: Modules,
    #[serde(default)]
    pub layout: ProjectLayout,
    #[serde(default)]
    pub theme: ThemeSettings,
    #[serde(default)]
    pub post: PostSettings,
    #[serde(default)]
    pub export: ExportSettings,
}

impl Default for Project {
    fn default() -> Self {
        Project {
            format: FORMAT.into(),
            version: VERSION,
            name: DEFAULT_NAME.into(),
            media: Media::default(),
            source: Source::default(),
            timeline: ProjectTimeline::default(),
            modules: Modules::default(),
            layout: ProjectLayout::default(),
            theme: ThemeSettings::default(),
            post: PostSettings::default(),
            export: ExportSettings::default(),
        }
    }
}

impl Project {
    pub fn timeline(&self) -> Timeline {
        Timeline {
            bpm: self.source.bpm,
            beats_per_bar: self.source.beats_per_bar,
            fragment: self.timeline.fragment,
            snap_to_bars: self.timeline.snap,
            duration: self.timeline.duration,
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Result<Project, String> {
        let p: Project = serde_json::from_str(text).map_err(|e| format!("файл проекта повреждён: {e}"))?;
        if p.format != FORMAT {
            return Err("это не проект LoopViz".into());
        }
        if p.version > VERSION {
            return Err(format!("проект из более новой версии LoopViz (формат {})", p.version));
        }
        Ok(p)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let tmp = path.with_extension("loopviz.tmp");
        std::fs::write(&tmp, self.to_json()).map_err(|e| format!("{}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn load(path: &Path) -> Result<Project, String> {
        Project::from_json(&std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?)
    }
}

/// Папка данных приложения. Пока рядом живёт Tauri-версия (её папка «LoopViz», моды старого формата),
/// нативная версия держит свои данные отдельно.
pub const APP_DIR: &str = "LoopViz-native";

/// Папки приложения по платформе: данные (медиа, моды) и настройки (автосохранение, недавние).
pub fn data_dir() -> PathBuf {
    let base = if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    };
    base.unwrap_or_else(std::env::temp_dir).join(APP_DIR)
}

/// Хеш содержимого для имени копии в кеше (FNV-1a 64 бита, достаточно для дедупликации своих файлов).
pub fn content_hash(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}{:08x}", bytes.len() as u32)
}

/// Копирует файл в кеш медиа (если его там ещё нет) и возвращает ссылку и путь копии.
pub fn store_media(path: &Path) -> Result<(MediaRef, PathBuf), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let hash = content_hash(&bytes);
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("bin").to_ascii_lowercase();
    let dir = data_dir().join("media");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = dir.join(format!("{hash}.{ext}"));
    if !target.is_file() {
        std::fs::write(&target, &bytes).map_err(|e| format!("{}: {e}", target.display()))?;
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok((MediaRef { name, hash, ext, size: bytes.len() as u64 }, target))
}

pub fn media_path(r: &MediaRef) -> PathBuf {
    data_dir().join("media").join(format!("{}.{}", r.hash, r.ext))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_roundtrip() {
        let mut p = Project::default();
        p.modules.select(Slot::Hero, Some("builtin.hero.sky-halo".into()));
        p.modules.set_param(Slot::Hero, "builtin.hero.sky-halo", "react", serde_json::json!(0.5));
        let back = Project::from_json(&p.to_json()).unwrap();
        assert_eq!(back, p);
    }
}
