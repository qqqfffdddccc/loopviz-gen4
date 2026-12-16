//! Рендер кадра: слои слотов (шейдеры модов в float16, 2D через vello), compositor, финальный проход.
//! Один и тот же код для превью (финал рисуется в проход iced) и для экспорта (финал в свою цель + yuv420p).

use std::collections::HashMap;

use loopviz_core::layout::Slot;
use loopviz_mods::drawlist::{Cap, DrawList, Item, Join};
use loopviz_mods::fonts::Fonts;
use vello::kurbo::{BezPath, Rect as KRect, Shape};

use crate::compose::{Compositor, Layer};
use crate::frame::{FrameDraw, SlotContent};
use crate::painter::Painter;
use crate::shader::{ShaderLayers, LAYER_FORMAT};

struct Tex {
    view: wgpu::TextureView,
    w: u32,
    h: u32,
}

fn texture(device: &wgpu::Device, label: &str, w: u32, h: u32, format: wgpu::TextureFormat, usage: wgpu::TextureUsages) -> Tex {
    let t = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    });
    Tex { view: t.create_view(&Default::default()), w: w.max(1), h: h.max(1) }
}

/// Слой слота: float16 для шейдеров и RGBA8 со storage для vello.
#[derive(Default)]
struct SlotTextures {
    float: Option<Tex>,
    vello: Option<Tex>,
}

/// Заглушка упавшего модуля: косая штриховка чернилами.
fn placeholder(w: f32, h: f32) -> DrawList {
    let mut items = Vec::new();
    let step = (h.min(w) / 12.0).max(8.0) as f64;
    let mut x = -(h as f64);
    while x < w as f64 {
        let mut p = BezPath::new();
        p.move_to((x, h as f64));
        p.line_to((x + h as f64, 0.0));
        items.push(Item::Stroke { path: p, color: [0.3, 0.3, 0.3, 0.35], width: 1.5, cap: Cap::Butt, join: Join::Miter, glow: None });
        x += step;
    }
    items.push(Item::Stroke { path: KRect::new(1.0, 1.0, w as f64 - 1.0, h as f64 - 1.0).to_path(0.1), color: [0.3, 0.3, 0.3, 0.6], width: 2.0, cap: Cap::Butt, join: Join::Miter, glow: None });
    DrawList { items }
}

pub struct FrameRenderer {
    painter: Painter,
    shaders: ShaderLayers,
    pub comp: Option<Compositor>,
    slots: HashMap<Slot, SlotTextures>,
    /// Ошибки рендера слотов за последний кадр (для интерфейса).
    pub errors: Vec<(Slot, String)>,
}

impl FrameRenderer {
    pub fn new(device: &wgpu::Device, fonts: &Fonts) -> Result<FrameRenderer, String> {
        Ok(FrameRenderer { painter: Painter::new(device, fonts)?, shaders: ShaderLayers::new(device), comp: None, slots: HashMap::new(), errors: Vec::new() })
    }

    fn slot_tex(&mut self, device: &wgpu::Device, slot: Slot, w: u32, h: u32, vello: bool) -> &wgpu::TextureView {
        let entry = self.slots.entry(slot).or_default();
        let place = if vello { &mut entry.vello } else { &mut entry.float };
        if place.as_ref().is_none_or(|t| t.w != w.max(1) || t.h != h.max(1)) {
            let usage = wgpu::TextureUsages::TEXTURE_BINDING
                | if vello { wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC } else { wgpu::TextureUsages::RENDER_ATTACHMENT };
            let format = if vello { wgpu::TextureFormat::Rgba8Unorm } else { LAYER_FORMAT };
            *place = Some(texture(device, slot.id(), w, h, format, usage));
        }
        &place.as_ref().unwrap().view
    }

    /// Рисует слои и собирает сцену с bloom. Финальный проход — отдельно (`draw_final` / `finish_to_out`).
    /// Работа vello уходит в очередь сразу, остальное записывается в `encoder`.
    pub fn render_scene(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, frame: &FrameDraw) {
        self.errors.clear();
        let (fw, fh) = (frame.width.max(2) & !1, frame.height.max(2) & !1);
        if self.comp.as_ref().is_none_or(|c| c.w != fw || c.h != fh) {
            self.comp = Some(Compositor::new(device, fw, fh));
        }
        // Каждый слой рисуется в свою текстуру; запоминаем, во что именно.
        let mut drawn: Vec<(usize, bool)> = Vec::new();
        for (i, zone) in frame.zones.iter().enumerate() {
            let (w, h) = (zone.rect.w.round().max(1.0) as u32, zone.rect.h.round().max(1.0) as u32);
            if let Some(vello) = self.render_content(device, queue, encoder, zone.slot, &zone.content, w, h) {
                drawn.push((i, vello));
            }
        }
        let overlay = frame.overlay.as_ref().and_then(|c| self.render_content(device, queue, encoder, Slot::Overlay, c, fw, fh));
        let mut layers = Vec::new();
        for &(i, vello) in &drawn {
            let zone = &frame.zones[i];
            let tex = self.slots.get(&zone.slot).and_then(|s| if vello { s.vello.as_ref() } else { s.float.as_ref() });
            if let Some(tex) = tex {
                layers.push(Layer {
                    view: &tex.view,
                    rect: [zone.rect.x, zone.rect.y, zone.rect.w, zone.rect.h],
                    glow: zone.glow,
                    srgb: vello,
                    feather: [zone.feather.0, zone.feather.1],
                });
            }
        }
        let _ = overlay;
        let comp = self.comp.as_ref().unwrap();
        comp.scene(device, queue, encoder, &layers, &frame.theme, &frame.post);
    }

    /// Рисует содержимое слота; Some(true) если в vello-текстуру, Some(false) если в float, None если пусто.
    #[allow(clippy::too_many_arguments)]
    fn render_content(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, slot: Slot, content: &SlotContent, w: u32, h: u32) -> Option<bool> {
        match content {
            SlotContent::Shader { program, uniforms, arrays } => {
                let view = self.slot_tex(device, slot, w, h, false).clone();
                if self.shaders.render(device, encoder, program, uniforms, arrays, &view) {
                    Some(false)
                } else {
                    let msg = self.shaders.errors.get(&program.id).cloned().unwrap_or_default();
                    self.errors.push((slot, msg));
                    self.render_list(device, queue, slot, &placeholder(w as f32, h as f32), w, h)
                }
            }
            SlotContent::Draw(list) => self.render_list(device, queue, slot, list, w, h),
            SlotContent::Failed => self.render_list(device, queue, slot, &placeholder(w as f32, h as f32), w, h),
        }
    }

    fn render_list(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, slot: Slot, list: &DrawList, w: u32, h: u32) -> Option<bool> {
        let view = self.slot_tex(device, slot, w, h, true).clone();
        match self.painter.render(device, queue, list, &view, w, h) {
            Ok(()) => Some(true),
            Err(e) => {
                self.errors.push((slot, e));
                None
            }
        }
    }

    /// Текстура оверлея последнего кадра (для финального прохода).
    pub fn overlay_view(&self, frame: &FrameDraw) -> Option<&wgpu::TextureView> {
        frame.overlay.as_ref()?;
        self.slots.get(&Slot::Overlay).and_then(|s| s.vello.as_ref()).map(|t| &t.view)
    }
}
