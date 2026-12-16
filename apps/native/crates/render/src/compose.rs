//! Нативный compositor: слоты кладутся на бумагу одним проходом в две цели (цвет и маска свечения),
//! затем mip-цепочка bloom, финальный проход (ореол, тонирование, виньетка, зерно, sRGB) и упаковка в yuv420p.
//! Всё на GPU, промежуточные цели в линейном float16. Порт compositor.ts и post/* из движка;
//! в отличие от движка, оверлей кладётся после ореола (иначе ореол высветляет тёмный текст).

use loopviz_core::post::PostSettings;
use loopviz_core::theme::Theme;

const BLOOM_LEVELS: usize = 6;
const GLOW_GAIN_MIN: f32 = 0.4;
const GLOW_GAIN_MAX: f32 = 1.6;
const BLOOM_K: f32 = 4.0;
const GRAIN_K: f32 = 0.14;
const GRAIN_FPS: f32 = 24.0;

/// Слой слота: текстура размера прямоугольника и как её положить.
pub struct Layer<'a> {
    pub view: &'a wgpu::TextureView,
    pub rect: [f32; 4],
    pub glow: f32,
    /// true для слоёв vello (RGBA8, sRGB без премультипликации), false для линейных float-слоёв.
    pub srgb: bool,
    /// Растушёвка верх/низ в долях высоты зоны.
    pub feather: [f32; 2],
}

fn bloom_weights(radius: f32) -> [f32; BLOOM_LEVELS] {
    let center = radius.clamp(0.0, 1.0);
    let mut w = [0.0; BLOOM_LEVELS];
    for (i, v) in w.iter_mut().enumerate() {
        let t = i as f32 / (BLOOM_LEVELS - 1) as f32;
        *v = (-((t - center) / 0.4).powi(2)).exp();
    }
    let sum: f32 = w.iter().sum();
    w.map(|v| v / sum)
}

fn raw_grain_cell(height: u32, grain_size: f32) -> f32 {
    (height as f32 / 1920.0) * (0.5 + 2.5 * grain_size.clamp(0.0, 1.0))
}

fn tex(device: &wgpu::Device, label: &str, w: u32, h: u32, format: wgpu::TextureFormat, usage: wgpu::TextureUsages) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

fn uniform(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

struct Level {
    view: wgpu::TextureView,
    w: u32,
    h: u32,
}

pub struct Compositor {
    pub w: u32,
    pub h: u32,
    module: wgpu::ShaderModule,
    sampler: wgpu::Sampler,
    scene: wgpu::TextureView,
    glow: wgpu::TextureView,
    down: Vec<Level>,
    up: Vec<Level>,
    pub out: wgpu::Texture,
    pub out_view: wgpu::TextureView,
    pub yuv: wgpu::Texture,
    yuv_view: wgpu::TextureView,
    quad_layout: wgpu::BindGroupLayout,
    quad_pipeline: wgpu::RenderPipeline,
    quad_bufs: Vec<wgpu::Buffer>,
    bloom_layout: wgpu::BindGroupLayout,
    down_pipeline: wgpu::RenderPipeline,
    up_pipeline: wgpu::RenderPipeline,
    bloom_bufs: Vec<wgpu::Buffer>,
    final_layout: wgpu::BindGroupLayout,
    final_pipelines: Vec<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    final_buf: wgpu::Buffer,
    /// Прозрачная текстура 1x1, если оверлея нет.
    empty: wgpu::TextureView,
    yuv_layout: wgpu::BindGroupLayout,
    yuv_pipeline: wgpu::RenderPipeline,
}

fn entry_tex(binding: u32, filterable: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn entry_uniform(binding: u32, vis: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vis,
        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

fn entry_sampler(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    layout: &wgpu::BindGroupLayout,
    vs: &str,
    fs: &str,
    targets: &[Option<wgpu::ColorTargetState>],
    strip: bool,
) -> wgpu::RenderPipeline {
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[layout], push_constant_ranges: &[] });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fs),
        layout: Some(&pl),
        vertex: wgpu::VertexState { module, entry_point: Some(vs), buffers: &[], compilation_options: Default::default() },
        fragment: Some(wgpu::FragmentState { module, entry_point: Some(fs), targets, compilation_options: Default::default() }),
        primitive: wgpu::PrimitiveState {
            topology: if strip { wgpu::PrimitiveTopology::TriangleStrip } else { wgpu::PrimitiveTopology::TriangleList },
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

fn pass<'a>(encoder: &'a mut wgpu::CommandEncoder, view: &'a wgpu::TextureView, clear: wgpu::Color) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
    })
}

impl Compositor {
    pub fn new(device: &wgpu::Device, w: u32, h: u32) -> Compositor {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("compose"),
            source: wgpu::ShaderSource::Wgsl(include_str!("compose.wgsl").into()),
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let rt = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let f16 = wgpu::TextureFormat::Rgba16Float;
        let (w, h) = (w.max(2) & !1, h.max(2) & !1);
        let scene = tex(device, "scene", w, h, f16, rt).create_view(&Default::default());
        let glow = tex(device, "glow", w, h, f16, rt).create_view(&Default::default());
        let level = |i: usize| {
            let (lw, lh) = (w.div_ceil(1 << (i + 1)).max(1), h.div_ceil(1 << (i + 1)).max(1));
            let t = tex(device, "bloom", lw, lh, wgpu::TextureFormat::R16Float, rt);
            let view = t.create_view(&Default::default());
            Level { view, w: lw, h: lh }
        };
        let down: Vec<Level> = (0..BLOOM_LEVELS).map(level).collect();
        let up: Vec<Level> = (0..BLOOM_LEVELS - 1).map(level).collect();
        let out = tex(device, "out", w, h, wgpu::TextureFormat::Rgba8Unorm, rt | wgpu::TextureUsages::COPY_SRC);
        let out_view = out.create_view(&Default::default());
        let yuv = tex(device, "yuv", w, h * 3 / 2, wgpu::TextureFormat::R8Unorm, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        let yuv_view = yuv.create_view(&Default::default());

        let both = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
        let quad_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[entry_uniform(0, both), entry_tex(1, true), entry_sampler(2)],
        });
        let premul = Some(wgpu::ColorTargetState { format: f16, blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL });
        let quad_pipeline = pipeline(device, &module, &quad_layout, "vs_quad", "fs_quad", &[premul.clone(), premul], true);
        let bloom_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[entry_uniform(0, wgpu::ShaderStages::FRAGMENT), entry_tex(1, true), entry_tex(2, true), entry_sampler(3)],
        });
        let r16 = Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::R16Float, blend: None, write_mask: wgpu::ColorWrites::ALL });
        let down_pipeline = pipeline(device, &module, &bloom_layout, "vs_full", "fs_down", &[r16.clone()], false);
        let up_pipeline = pipeline(device, &module, &bloom_layout, "vs_full", "fs_up", &[r16], false);
        let final_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[entry_uniform(0, wgpu::ShaderStages::FRAGMENT), entry_tex(1, true), entry_tex(2, true), entry_sampler(3), entry_tex(4, true)],
        });
        let yuv_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[entry_tex(0, false)] });
        let r8 = Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::R8Unorm, blend: None, write_mask: wgpu::ColorWrites::ALL });
        let yuv_pipeline = pipeline(device, &module, &yuv_layout, "vs_full", "fs_yuv", &[r8], false);
        let mut c = Compositor {
            w,
            h,
            module,
            sampler,
            scene,
            glow,
            down,
            up,
            out,
            out_view,
            yuv,
            yuv_view,
            quad_layout,
            quad_pipeline,
            quad_bufs: (0..8).map(|_| uniform(device, 48)).collect(),
            bloom_layout,
            down_pipeline,
            up_pipeline,
            bloom_bufs: (0..BLOOM_LEVELS * 2).map(|_| uniform(device, 32)).collect(),
            final_layout,
            final_pipelines: Vec::new(),
            final_buf: uniform(device, 48),
            empty: tex(device, "empty", 1, 1, wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureUsages::TEXTURE_BINDING).create_view(&Default::default()),
            yuv_layout,
            yuv_pipeline,
        };
        c.final_pipeline(device, wgpu::TextureFormat::Rgba8Unorm);
        c
    }

    fn final_pipeline(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) -> usize {
        if let Some(i) = self.final_pipelines.iter().position(|(f, _)| *f == format) {
            return i;
        }
        let t = Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL });
        let p = pipeline(device, &self.module, &self.final_layout, "vs_full", "fs_final", &[t], false);
        self.final_pipelines.push((format, p));
        self.final_pipelines.len() - 1
    }

    /// Слоты и bloom: всё, кроме финального прохода.
    pub fn scene(&self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, layers: &[Layer], theme: &Theme, post: &PostSettings) {
        let (w, h) = (self.w as f32, self.h as f32);
        // 1. Слоты на бумагу и в маску свечения.
        let groups: Vec<wgpu::BindGroup> = layers
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let u: [f32; 12] = [
                    l.rect[0], l.rect[1], l.rect[2], l.rect[3], w, h, l.glow, if l.srgb { 1.0 } else { 0.0 }, l.feather[0], l.feather[1], 0.0, 0.0,
                ];
                queue.write_buffer(&self.quad_bufs[i], 0, bytemuck::cast_slice(&u));
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &self.quad_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: self.quad_bufs[i].as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(l.view) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    ],
                })
            })
            .collect();
        {
            let bg = theme.bg;
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("slots"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &self.scene,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color { r: bg[0] as f64, g: bg[1] as f64, b: bg[2] as f64, a: 1.0 }),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &self.glow,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                    }),
                ],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            rp.set_pipeline(&self.quad_pipeline);
            for g in &groups {
                rp.set_bind_group(0, g, &[]);
                rp.draw(0..4, 0..1);
            }
        }
        // 2. Bloom: префильтр + даунсэмпл, затем апсэмпл с весами уровней.
        let weights = bloom_weights(post.bloom_radius);
        let mut k = 0;
        let mut bloom_pass = |encoder: &mut wgpu::CommandEncoder, pipe: &wgpu::RenderPipeline, a: &wgpu::TextureView, b: &wgpu::TextureView, texel: [f32; 2], weight: f32, low: f32, pre: f32, dst: &wgpu::TextureView| {
            let u: [f32; 8] = [texel[0], texel[1], weight, low, pre, 0.0, 0.0, 0.0];
            queue.write_buffer(&self.bloom_bufs[k], 0, bytemuck::cast_slice(&u));
            let g = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.bloom_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.bloom_bufs[k].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(a) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(b) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            });
            k += 1;
            let mut rp = pass(encoder, dst, wgpu::Color::BLACK);
            rp.set_pipeline(pipe);
            rp.set_bind_group(0, &g, &[]);
            rp.draw(0..3, 0..1);
        };
        bloom_pass(encoder, &self.down_pipeline, &self.glow, &self.glow, [1.0 / w, 1.0 / h], 0.0, 0.0, 1.0, &self.down[0].view);
        for i in 1..BLOOM_LEVELS {
            let src = &self.down[i - 1];
            bloom_pass(encoder, &self.down_pipeline, &src.view, &src.view, [1.0 / src.w as f32, 1.0 / src.h as f32], 0.0, 0.0, 0.0, &self.down[i].view);
        }
        let mut low = &self.down[BLOOM_LEVELS - 1];
        for i in (0..BLOOM_LEVELS - 1).rev() {
            let low_weight = if i == BLOOM_LEVELS - 2 { weights[BLOOM_LEVELS - 1] } else { 1.0 };
            bloom_pass(
                encoder,
                &self.up_pipeline,
                &low.view,
                &self.down[i].view,
                [1.0 / low.w as f32, 1.0 / low.h as f32],
                weights[i],
                low_weight,
                0.0,
                &self.up[i].view,
            );
            low = &self.up[i];
        }
    }

    /// Конвейер финального прохода под формат цели (экран iced или выход экспорта).
    pub fn final_pipeline_for(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) -> usize {
        self.final_pipeline(device, format)
    }

    pub fn final_pipeline_at(&self, index: usize) -> &wgpu::RenderPipeline {
        &self.final_pipelines[index].1
    }

    /// Готовит финальный проход: uniform и группа привязок. Рисуется потом в любой проход (`draw_final`).
    pub fn prepare_final(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        theme: &Theme,
        post: &PostSettings,
        t: f32,
        overlay: Option<&wgpu::TextureView>,
        srgb_target: bool,
    ) -> wgpu::BindGroup {
        let gain = GLOW_GAIN_MIN + (GLOW_GAIN_MAX - GLOW_GAIN_MIN) * theme.glow;
        let cell = raw_grain_cell(self.h, post.grain_size);
        let seed = ((t.max(0.0) * GRAIN_FPS).floor() as u32) % 1_048_576;
        let u: [f32; 12] = [
            theme.accent_glow[0],
            theme.accent_glow[1],
            theme.accent_glow[2],
            post.bloom_strength * gain * BLOOM_K,
            theme.ink[0],
            theme.ink[1],
            theme.ink[2],
            post.vignette,
            post.grain * GRAIN_K * cell.min(1.0),
            cell.max(1.0),
            seed as f32,
            if srgb_target { 1.0 } else { 0.0 },
        ];
        queue.write_buffer(&self.final_buf, 0, bytemuck::cast_slice(&u));
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.final_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.final_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&self.scene) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&self.up[0].view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(overlay.unwrap_or(&self.empty)) },
            ],
        })
    }

    /// Финальный проход во внутренний выход (экспорт).
    pub fn finish_to_out(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, theme: &Theme, post: &PostSettings, t: f32, overlay: Option<&wgpu::TextureView>) {
        let idx = self.final_pipeline(device, wgpu::TextureFormat::Rgba8Unorm);
        let g = self.prepare_final(device, queue, theme, post, t, overlay, false);
        let mut rp = pass(encoder, &self.out_view, wgpu::Color::BLACK);
        rp.set_pipeline(&self.final_pipelines[idx].1);
        rp.set_bind_group(0, &g, &[]);
        rp.draw(0..3, 0..1);
    }

    /// Готовый кадр (out) -> yuv420p в текстуре W x 1.5H.
    pub fn pack_yuv(&self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder) {
        let g = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.yuv_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&self.out_view) }],
        });
        let mut rp = pass(encoder, &self.yuv_view, wgpu::Color::BLACK);
        rp.set_pipeline(&self.yuv_pipeline);
        rp.set_bind_group(0, &g, &[]);
        rp.draw(0..3, 0..1);
    }
}
