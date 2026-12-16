//! Небо HALO SUN как виджет iced `shader`: один полноэкранный проход wgpu с uniform-буфером.

use std::sync::atomic::{AtomicU64, Ordering};

use iced::mouse;
use iced::wgpu;
use iced::widget::shader::{self, Viewport};
use iced::Rectangle;

/// Счётчик реально отрисованных кадров превью (prepare вызывается раз на кадр рендера).
pub static RENDERED: AtomicU64 = AtomicU64::new(0);
static PREVIEW_PX: AtomicU64 = AtomicU64::new(0);

/// Размер превью в физических пикселях на последнем кадре.
pub fn preview_size() -> (u32, u32) {
    let v = PREVIEW_PX.load(Ordering::Relaxed);
    ((v >> 32) as u32, v as u32)
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniforms {
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
    pub d: [f32; 4],
    pub accent: [f32; 4],
    pub glow: [f32; 4],
    pub sw_r: [f32; 4],
    pub sw_w: [f32; 4],
    pub sw_a: [f32; 4],
}

/// Программа виджета: просто несёт готовые uniforms текущего кадра.
pub struct Sky {
    pub uniforms: Uniforms,
}

impl<Message> shader::Program<Message> for Sky {
    type State = ();
    type Primitive = SkyPrimitive;

    fn draw(&self, _state: &(), _cursor: mouse::Cursor, _bounds: Rectangle) -> SkyPrimitive {
        SkyPrimitive { uniforms: self.uniforms }
    }
}

#[derive(Debug)]
pub struct SkyPrimitive {
    uniforms: Uniforms,
}

pub struct SkyPipeline {
    pipeline: wgpu::RenderPipeline,
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    manual_srgb: bool,
}

impl shader::Pipeline for SkyPipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        eprintln!("[sky] target format {format:?}");
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("halo"),
            source: wgpu::ShaderSource::Wgsl(include_str!("halo.wgsl").into()),
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("halo uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("halo"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        SkyPipeline { pipeline, buffer, bind_group, manual_srgb: !format.is_srgb() }
    }
}

impl shader::Primitive for SkyPrimitive {
    type Pipeline = SkyPipeline;

    fn prepare(
        &self,
        pipeline: &mut SkyPipeline,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let k = viewport.scale_factor() as f32;
        let (w, h) = ((bounds.width * k).round() as u64, (bounds.height * k).round() as u64);
        PREVIEW_PX.store((w << 32) | h, Ordering::Relaxed);
        let mut u = self.uniforms;
        u.d[3] = bounds.width / bounds.height.max(1.0);
        u.accent[3] = if pipeline.manual_srgb { 1.0 } else { 0.0 };
        queue.write_buffer(&pipeline.buffer, 0, bytemuck::bytes_of(&u));
        RENDERED.fetch_add(1, Ordering::Relaxed);
    }

    fn draw(&self, pipeline: &SkyPipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &pipeline.bind_group, &[]);
        pass.draw(0..3, 0..1);
        true
    }
}

/// Наибольшая chroma при тех же L и H, которая ещё попадает в sRGB (как `clampToGamut` в теме).
pub fn gamut_chroma(l: f32, c: f32, h_deg: f32) -> f32 {
    if in_gamut(oklch_raw(l, c, h_deg)) {
        return c;
    }
    let (mut lo, mut hi) = (0.0f32, c);
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if in_gamut(oklch_raw(l, mid, h_deg)) { lo = mid } else { hi = mid }
    }
    lo
}

fn in_gamut(rgb: [f32; 3]) -> bool {
    rgb.iter().all(|v| (-1e-4..=1.0 + 1e-4).contains(v))
}

/// OKLCH -> линейный sRGB с обрезкой каналов в 0..1 (`oklchToLinear`). Chroma подгоняется вызывающим через `gamut_chroma`.
pub fn oklch_to_linear(l: f32, c: f32, h_deg: f32) -> [f32; 3] {
    let c = gamut_chroma(l, c, h_deg);
    oklch_raw(l, c, h_deg).map(|v| v.clamp(0.0, 1.0))
}

fn oklch_raw(l: f32, c: f32, h_deg: f32) -> [f32; 3] {
    let h = h_deg.to_radians();
    let (a, b) = (c * h.cos(), c * h.sin());
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l3, m3, s3) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    [
        4.076_741_7 * l3 - 3.307_711_6 * m3 + 0.230_969_94 * s3,
        -1.268_438 * l3 + 2.609_757_4 * m3 - 0.341_319_4 * s3,
        -0.004_196_086_3 * l3 - 0.703_418_6 * m3 + 1.707_614_7 * s3,
    ]
}

impl SkyPipeline {
    /// Кадр вне окна (для замера стоимости шейдера и будущего экспорта).
    pub fn render_offscreen(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, u: &Uniforms) {
        let mut u = *u;
        u.accent[3] = if self.manual_srgb { 1.0 } else { 0.0 };
        queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(&u));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("halo offscreen"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}
