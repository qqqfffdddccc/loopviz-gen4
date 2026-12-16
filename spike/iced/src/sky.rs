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
        SkyPipeline::build(device, format, !format.is_srgb())
    }
}

impl SkyPipeline {
    /// Небо для compositor: линейный float-слой без кодирования sRGB.
    pub fn new_linear(device: &wgpu::Device) -> SkyPipeline {
        SkyPipeline::build(device, wgpu::TextureFormat::Rgba16Float, false)
    }

    fn build(device: &wgpu::Device, format: wgpu::TextureFormat, manual_srgb: bool) -> SkyPipeline {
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
        SkyPipeline { pipeline, buffer, bind_group, manual_srgb }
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

// ---------- расчёт кадра HALO SUN (halo.ts update + halo-pulse.ts) ----------

const LOOP_BARS: f32 = 4.0;
const BASE_CORE_R: f32 = 0.035;
const BASE_HALO_R: f32 = 0.3;

pub struct HaloParams {
    pub react: f32,
    pub glow: f32,
    pub halo: f32,
    /// Ширина / высота слоя.
    pub aspect: f32,
}

/// Тема EMBER (тема по умолчанию в theme-presets.ts), всё в линейном RGB, как buildTheme в theme.ts.
#[derive(Clone, Copy)]
pub struct Theme {
    pub bg: [f32; 3],
    pub ink: [f32; 3],
    pub accent: [f32; 3],
    pub accent_glow: [f32; 3],
    pub glow: f32,
}

pub fn ember_theme() -> Theme {
    let (l, c, h, tint, g) = (0.7f32, 0.19f32, 40.0f32, 0.5f32, 0.6f32);
    let chroma_scale = (c / 0.08).min(1.0);
    let base_c = gamut_chroma(l, c, h);
    Theme {
        bg: oklch_to_linear(0.968, 0.016 * tint * chroma_scale, h),
        ink: oklch_to_linear(0.255, 0.004 + (0.02 - 0.004) * tint * chroma_scale, h),
        accent: oklch_to_linear(l, base_c, h),
        accent_glow: oklch_to_linear((l + 0.07 + 0.09 * g).min(0.96), base_c * (1.05 + 0.3 * g), h),
        glow: g,
    }
}

pub struct HaloInfo {
    pub kick: f32,
    pub core_scale: f32,
    pub waves: usize,
    pub sample: crate::analysis::AudioSample,
}

pub fn halo_frame(analysis: Option<&crate::analysis::Analysis>, t: f32, p: &HaloParams, theme: &Theme) -> (Uniforms, HaloInfo) {
    use crate::analysis as an;
    let (bpm, sample) = match analysis {
        Some(a) => (a.bpm, a.sample(t)),
        None => (120.0, Default::default()),
    };
    let beat = t * bpm / 60.0;
    let bar = beat / 4.0;
    let r = p.react;
    let drive = an::halo_drive(&sample, beat, r);
    let halo_r = BASE_HALO_R * (p.aspect * 1.3).min(1.0) * drive.ring_scale;
    let cycles = bar / LOOP_BARS;
    let theta = (cycles - cycles.floor()) * std::f32::consts::TAU;
    let rings = match analysis {
        Some(a) if !a.onsets.is_empty() => an::active_rings(&a.onsets, t, an::SHOCKWAVE_LIFE_SEC, (0.0, a.duration), an::SHOCKWAVE_MAX),
        _ => an::beat_rings(beat, bpm, an::SHOCKWAVE_MAX),
    };
    let gain = 0.3 + 0.7 * r;
    let (mut sw_r, mut sw_w, mut sw_a) = ([0.0; 4], [0.0; 4], [0.0; 4]);
    for (i, ring) in rings.iter().take(4).enumerate() {
        let (rad, w, al) = an::shockwave_state(ring.age, ring.strength * gain);
        sw_r[i] = rad * halo_r;
        sw_w[i] = w * halo_r;
        sw_a[i] = al;
    }
    let u = Uniforms {
        a: [theta, 0.8, 0.1, halo_r],
        b: [(p.halo * (0.6 + 0.9 * r * drive.kick)).min(1.5), (p.halo * (0.45 + 1.1 * r * drive.kick)).min(1.6), 0.6, 0.35],
        c: [0.8 + r * (0.8 * drive.level + 0.5 * drive.kick), BASE_CORE_R * drive.core_scale, drive.sparkle, p.glow],
        d: [drive.bloom, 0.012 * (0.4 + 0.6 * p.glow), drive.kick * r, p.aspect],
        accent: [theme.accent[0], theme.accent[1], theme.accent[2], 0.0],
        glow: [theme.accent_glow[0], theme.accent_glow[1], theme.accent_glow[2], 0.0],
        sw_r,
        sw_w,
        sw_a,
    };
    let waves = sw_a.iter().filter(|&&a| a > 0.0).count();
    (u, HaloInfo { kick: drive.kick, core_scale: drive.core_scale, waves, sample })
}
