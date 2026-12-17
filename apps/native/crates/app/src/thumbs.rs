//! Миниатюры модулей для выбора в инспекторе. Каждый модуль рисуется на отдельном GPU-устройстве
//! в своей зоне на весь кадр, с текущими звуком, MIDI и темой проекта.

use std::sync::Arc;

use iced::widget::image::Handle;
use loopviz_core::layout::{Layout, Slot};
use loopviz_mods::fonts::Fonts;
use loopviz_render::export;
use loopviz_render::renderer::FrameRenderer;
use loopviz_render::scene::{SceneBuilder, SceneSpec, SlotModule};

pub const W: u32 = 162;
pub const H: u32 = 288;

pub struct Job {
    pub entries: Vec<(String, Slot, Arc<str>, serde_json::Map<String, serde_json::Value>)>,
    pub base: SceneSpec,
}

pub type Thumbs = Vec<(String, Handle)>;

/// Рисует миниатюры; ошибка устройства или модуля пропускает только этот модуль.
pub fn render(job: Job, fonts: Arc<Fonts>) -> Result<Thumbs, String> {
    let mut scene = SceneBuilder::new(fonts.clone())?;
    let (device, queue, _) = export::headless_device()?;
    let mut renderer = FrameRenderer::new(&device, &fonts)?;
    let mut out = Vec::new();
    for (id, slot, source, params) in job.entries {
        let mut spec = job.base.clone();
        spec.modules.clear();
        spec.modules.insert(slot, SlotModule { id: id.clone(), source, params });
        // Зона модуля на весь кадр; текстовый слой — поверх пустой бумаги.
        let mut layout = Layout::default();
        for z in Slot::ZONES {
            if z != slot {
                layout = layout.with_hidden(z, true);
            }
        }
        spec.layout = layout;
        spec.gap = 0.0;
        spec.feather = 0.0;
        let mut rgba = Vec::new();
        for t in [0.4f32, 0.9, 1.4] {
            let frame = scene.build(&spec, t, W, H);
            rgba = export::render_rgba(&device, &queue, &mut renderer, &frame);
        }
        if scene.errors.contains_key(&slot) {
            continue;
        }
        out.push((id, Handle::from_rgba(W, H, rgba)));
    }
    Ok(out)
}
