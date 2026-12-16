//! Картинки для модов (логотип и т. п.): значение параметра `media:<хеш>.<ext>` из кеша медиа или путь к файлу.
//! Декодируются один раз и делятся между хостом (размер для раскладки) и рендером (уже готовые пиксели).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// RGBA8 без премультипликации.
#[derive(Debug)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
}

#[derive(Default)]
pub struct ImageStore {
    cache: Mutex<HashMap<String, Option<Arc<Image>>>>,
}

fn resolve(src: &str) -> Option<PathBuf> {
    if let Some(file) = src.strip_prefix("media:") {
        if file.contains('/') || file.contains('\\') || file.contains("..") {
            return None;
        }
        return Some(loopviz_core::project::data_dir().join("media").join(file));
    }
    let p = PathBuf::from(src);
    p.is_absolute().then_some(p)
}

impl ImageStore {
    /// Картинка по значению параметра; None, если пусто или не читается (ошибка кешируется).
    pub fn get(&self, src: &str) -> Option<Arc<Image>> {
        if src.is_empty() {
            return None;
        }
        let mut cache = self.cache.lock().unwrap();
        if let Some(v) = cache.get(src) {
            return v.clone();
        }
        let img = resolve(src).and_then(|p| image::open(p).ok()).map(|i| {
            let rgba = i.to_rgba8();
            Arc::new(Image { width: rgba.width(), height: rgba.height(), rgba: Arc::new(rgba.into_raw()) })
        });
        // Кеш небольшой: логотипы проекта, а не галерея.
        if cache.len() > 32 {
            cache.clear();
        }
        cache.insert(src.to_string(), img.clone());
        img
    }
}
