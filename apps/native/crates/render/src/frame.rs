//! Кадр для рендера: всё, что нужно GPU, без JS и без ссылок на хост модов. Собирается в потоке интерфейса
//! (или экспорта), рисуется там, где есть wgpu-устройство.

use std::sync::Arc;

use loopviz_core::layout::{Rect, Slot};
use loopviz_core::post::PostSettings;
use loopviz_core::theme::Theme;
use loopviz_mods::drawlist::DrawList;
use loopviz_mods::shader::ShaderProgram;

pub enum SlotContent {
    Shader { program: Arc<ShaderProgram>, uniforms: Vec<u8>, arrays: Vec<u8> },
    Draw(DrawList),
    /// Модуль упал или не загрузился: слот показывает заглушку.
    Failed,
}

pub struct ZoneDraw {
    pub slot: Slot,
    pub rect: Rect,
    /// Растушёвка верх/низ, доли высоты зоны.
    pub feather: (f32, f32),
    pub glow: f32,
    pub content: SlotContent,
}

pub struct FrameDraw {
    pub width: u32,
    pub height: u32,
    pub t: f32,
    pub theme: Theme,
    pub post: PostSettings,
    pub zones: Vec<ZoneDraw>,
    pub overlay: Option<SlotContent>,
}
