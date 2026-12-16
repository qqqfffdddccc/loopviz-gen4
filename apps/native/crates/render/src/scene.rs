//! Сцена: всё, из чего собирается кадр (таймлайн, раскладка, тема, пост, моды по слотам, звук, MIDI),
//! и сборщик кадров на своём хосте модов. Спецификация — данные (Clone + Send), её можно отдать потоку экспорта;
//! сборщик живёт в одном потоке, потому что QuickJS не Send.

use std::collections::HashMap;
use std::sync::Arc;

use loopviz_core::analysis::Analysis;
use loopviz_core::frame::{self, FrameContext, Size};
use loopviz_core::layout::{Layout, Slot, DEFAULT_FEATHER};
use loopviz_core::midi::MidiQuery;
use loopviz_core::post::PostSettings;
use loopviz_core::theme::ThemeSettings;
use loopviz_core::timeline::Timeline;
use loopviz_mods::fonts::Fonts;
use loopviz_mods::host::{ModHost, ModInfo, SlotOutput};

use crate::frame::{FrameDraw, SlotContent, ZoneDraw};

/// Мод, выбранный в слоте: код и значения параметров.
#[derive(Clone, Debug)]
pub struct SlotModule {
    pub id: String,
    pub source: Arc<str>,
    pub params: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone)]
pub struct SceneSpec {
    pub timeline: Timeline,
    pub layout: Layout,
    /// Отступ между зонами, доля высоты кадра.
    pub gap: f32,
    pub feather: f32,
    pub theme: ThemeSettings,
    pub post: PostSettings,
    pub modules: HashMap<Slot, SlotModule>,
    pub analysis: Option<Arc<Analysis>>,
    pub midi: Option<Arc<MidiQuery>>,
}

impl Default for SceneSpec {
    fn default() -> Self {
        SceneSpec {
            timeline: Timeline::default(),
            layout: Layout::default(),
            gap: 0.0,
            feather: DEFAULT_FEATHER,
            theme: ThemeSettings::default(),
            post: PostSettings::default(),
            modules: HashMap::new(),
            analysis: None,
            midi: None,
        }
    }
}

struct Loaded {
    key: String,
    id: String,
    source: Arc<str>,
    info: Result<ModInfo, String>,
}

pub struct SceneBuilder {
    host: ModHost,
    loaded: HashMap<Slot, Loaded>,
    generation: u64,
    peaks_of: Option<*const Analysis>,
    /// Последняя ошибка по слоту (загрузка или кадр).
    pub errors: HashMap<Slot, String>,
}

impl SceneBuilder {
    pub fn new(fonts: Arc<Fonts>) -> Result<SceneBuilder, String> {
        Ok(SceneBuilder { host: ModHost::new(fonts)?, loaded: HashMap::new(), generation: 0, peaks_of: None, errors: HashMap::new() })
    }

    /// Загружает мод без привязки к слоту: проверка мода и чтение его схемы параметров.
    pub fn inspect(&mut self, source: &str) -> Result<ModInfo, String> {
        self.generation += 1;
        let key = format!("inspect:{}", self.generation);
        let info = self.host.load(&key, source);
        self.host.unload(&key);
        info
    }

    /// Приводит загруженные моды и статические данные в соответствие со спецификацией.
    pub fn sync(&mut self, spec: &SceneSpec) {
        for slot in Slot::ALL {
            let wanted = spec.modules.get(&slot);
            let current = self.loaded.get(&slot);
            let same = match (wanted, current) {
                (Some(w), Some(c)) => w.id == c.id && Arc::ptr_eq(&w.source, &c.source),
                (None, None) => true,
                _ => false,
            };
            if same {
                continue;
            }
            if let Some(old) = self.loaded.remove(&slot) {
                self.host.unload(&old.key);
            }
            self.errors.remove(&slot);
            if let Some(m) = wanted {
                self.generation += 1;
                let key = format!("{}:{}:{}", slot.id(), m.id, self.generation);
                let info = self.host.load(&key, &m.source).and_then(|i| {
                    if i.slot == slot { Ok(i) } else { Err(format!("мод для слота «{}», а не «{}»", i.slot.id(), slot.id())) }
                });
                if let Err(e) = &info {
                    self.errors.insert(slot, e.clone());
                }
                self.loaded.insert(slot, Loaded { key, id: m.id.clone(), source: m.source.clone(), info });
            }
        }
        let ptr = spec.analysis.as_ref().map(Arc::as_ptr);
        if ptr != self.peaks_of {
            let peaks = spec.analysis.as_ref().map(|a| a.peaks.as_slice()).unwrap_or(&[]);
            if let Err(e) = self.host.set_static(peaks) {
                eprintln!("[scene] пики волны: {e}");
            }
            self.peaks_of = ptr;
        }
    }

    /// Схема параметров мода в слоте (для инспектора).
    pub fn info(&self, slot: Slot) -> Option<&ModInfo> {
        self.loaded.get(&slot).and_then(|l| l.info.as_ref().ok())
    }

    fn run(&mut self, spec: &SceneSpec, slot: Slot, w: u32, h: u32, theme: &loopviz_core::theme::Theme) -> Option<SlotContent> {
        let loaded = self.loaded.get(&slot)?;
        let info = match &loaded.info {
            Ok(i) => i,
            Err(_) => return Some(SlotContent::Failed),
        };
        let mut params = info.defaults();
        if let Some(m) = spec.modules.get(&slot) {
            for (k, v) in &m.params {
                if params.contains_key(k) {
                    params.insert(k.clone(), v.clone());
                }
            }
        }
        let params = serde_json::Value::Object(params).to_string();
        match self.host.run(&loaded.key, info, &params, w.max(1), h.max(1), theme) {
            Ok(SlotOutput::Shader { program, uniforms, arrays }) => Some(SlotContent::Shader { program, uniforms, arrays }),
            Ok(SlotOutput::Draw(list)) => Some(SlotContent::Draw(list)),
            Err(e) => {
                self.errors.insert(slot, e);
                Some(SlotContent::Failed)
            }
        }
    }

    /// Кадр в момент t ролика размером w x h.
    pub fn build(&mut self, spec: &SceneSpec, t: f32, w: u32, h: u32) -> FrameDraw {
        self.sync(spec);
        let theme = spec.theme.build();
        let size = Size { w, h, dpr: 1.0 };
        let ctx = FrameContext { analysis: spec.analysis.as_deref(), midi: spec.midi.as_deref(), timeline: &spec.timeline, theme: &theme, size };
        let audio = frame::sample_at(&ctx, t);
        let input = frame::build(t, &ctx, &audio);
        if let Err(e) = self.host.set_frame(&serde_json::to_string(&input).unwrap_or_default()) {
            eprintln!("[scene] кадр: {e}");
        }
        let rects = spec.layout.slot_rects(w as f32, h as f32, spec.gap * h as f32);
        let feathers = Layout::feathers(&rects, spec.feather);
        let mut zones = Vec::new();
        for (r, (_, top, bottom)) in rects.iter().zip(feathers) {
            if r.rect.h < 1.0 {
                continue;
            }
            let Some(content) = self.run(spec, r.slot, r.rect.w.round() as u32, r.rect.h.round() as u32, &theme) else { continue };
            zones.push(ZoneDraw { slot: r.slot, rect: r.rect, feather: (top, bottom), glow: spec.post.slot_glow.get(r.slot), content });
        }
        let overlay = self.run(spec, Slot::Overlay, w, h, &theme);
        FrameDraw { width: w, height: h, t, theme, post: spec.post, zones, overlay }
    }
}
