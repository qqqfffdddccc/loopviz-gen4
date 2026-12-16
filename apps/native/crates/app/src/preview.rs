//! Превью: виджет iced `shader`, который рисует полный кадр LoopViz на устройстве iced.
//! Слои, compositor и bloom рисуются в `prepare` (своя команда в очередь), финальный проход — в проход iced.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use iced::mouse;
use iced::wgpu;
use iced::widget::shader::{self, Viewport};
use iced::Rectangle;
use loopviz_mods::fonts::Fonts;
use loopviz_render::frame::FrameDraw;
use loopviz_render::renderer::FrameRenderer;

/// Счётчик отрисованных кадров превью.
pub static RENDERED: AtomicU64 = AtomicU64::new(0);

pub struct Preview {
    pub frame: Option<Arc<FrameDraw>>,
}

impl<Message> shader::Program<Message> for Preview {
    type State = ();
    type Primitive = PreviewPrimitive;

    fn draw(&self, _state: &(), _cursor: mouse::Cursor, _bounds: Rectangle) -> PreviewPrimitive {
        PreviewPrimitive { frame: self.frame.clone() }
    }
}

pub struct PreviewPrimitive {
    frame: Option<Arc<FrameDraw>>,
}

impl std::fmt::Debug for PreviewPrimitive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PreviewPrimitive")
    }
}

pub struct PreviewPipeline {
    /// Mutex только ради Sync: vello Renderer не Sync, а iced требует Sync от конвейера. Блокируется в потоке рендера.
    renderer: Option<Mutex<FrameRenderer>>,
    format: wgpu::TextureFormat,
    final_index: Option<usize>,
    group: Option<wgpu::BindGroup>,
    error: Option<String>,
}

impl shader::Pipeline for PreviewPipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let fonts = Fonts::builtin();
        let (renderer, error) = match FrameRenderer::new(device, &fonts) {
            Ok(r) => (Some(Mutex::new(r)), None),
            Err(e) => (None, Some(e)),
        };
        if let Some(e) = &error {
            eprintln!("[preview] рендер не создан: {e}");
        }
        PreviewPipeline { renderer, format, final_index: None, group: None, error }
    }
}

impl shader::Primitive for PreviewPrimitive {
    type Pipeline = PreviewPipeline;

    fn prepare(&self, pipeline: &mut PreviewPipeline, device: &wgpu::Device, queue: &wgpu::Queue, _bounds: &Rectangle, _viewport: &Viewport) {
        pipeline.group = None;
        let (Some(frame), Some(lock)) = (&self.frame, pipeline.renderer.as_ref()) else { return };
        let mut renderer = lock.lock().unwrap();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("preview") });
        renderer.render_scene(device, queue, &mut encoder, frame);
        queue.submit([encoder.finish()]);
        let overlay = renderer.overlay_view(frame).cloned();
        let comp = renderer.comp.as_mut().unwrap();
        let idx = comp.final_pipeline_for(device, pipeline.format);
        pipeline.final_index = Some(idx);
        pipeline.group = Some(comp.prepare_final(device, queue, &frame.theme, &frame.post, frame.t, overlay.as_ref(), pipeline.format.is_srgb()));
        RENDERED.fetch_add(1, Ordering::Relaxed);
        let _ = &pipeline.error;
    }

    fn draw(&self, pipeline: &PreviewPipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        let (Some(group), Some(idx), Some(lock)) = (&pipeline.group, pipeline.final_index, &pipeline.renderer) else { return true };
        let renderer = lock.lock().unwrap();
        let Some(comp) = &renderer.comp else { return true };
        pass.set_pipeline(comp.final_pipeline_at(idx));
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
        true
    }
}
