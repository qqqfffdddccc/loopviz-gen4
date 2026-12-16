//! Шейдерные слои модов: конвейер wgpu на программу (кеш по id), рендер в float16-текстуру слота.

use std::collections::HashMap;

use loopviz_mods::shader::ShaderProgram;

const VERTEX_WGSL: &str = r#"
struct VsOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn main(@builtin(vertex_index) vi: u32) -> VsOut {
  let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
  let y = f32(vi & 2u) * 2.0 - 1.0;
  var o: VsOut;
  o.pos = vec4<f32>(x, y, 0.0, 1.0);
  // vUv как в WebGL: (0,0) внизу слева.
  o.uv = vec2<f32>(x, y) * 0.5 + 0.5;
  return o;
}
"#;

pub const LAYER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

struct Compiled {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    size: u64,
    array_size: u64,
}

pub struct ShaderLayers {
    vs: wgpu::ShaderModule,
    cache: HashMap<u64, Compiled>,
    /// Ошибки компиляции по id программы (WGSL от naga, но драйвер всё равно может отказать).
    pub errors: HashMap<u64, String>,
}

impl ShaderLayers {
    pub fn new(device: &wgpu::Device) -> ShaderLayers {
        let vs = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("mod vs"), source: wgpu::ShaderSource::Wgsl(VERTEX_WGSL.into()) });
        ShaderLayers { vs, cache: HashMap::new(), errors: HashMap::new() }
    }

    fn compiled(&mut self, device: &wgpu::Device, program: &ShaderProgram) -> Option<&Compiled> {
        if self.errors.contains_key(&program.id) {
            return None;
        }
        if !self.cache.contains_key(&program.id) {
            device.push_error_scope(wgpu::ErrorFilter::Validation);
            let fs = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("mod fs"), source: wgpu::ShaderSource::Wgsl(program.wgsl.as_str().into()) });
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: None,
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
                        count: None,
                    },
                ],
            });
            let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[&layout], push_constant_ranges: &[] });
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("mod"),
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &self.vs, entry_point: Some("main"), buffers: &[], compilation_options: Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &fs,
                    entry_point: Some("main"),
                    targets: &[Some(wgpu::ColorTargetState { format: LAYER_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });
            if let Some(e) = pollster::block_on(device.pop_error_scope()) {
                eprintln!("[render] шейдер мода не собран: {e}");
                self.errors.insert(program.id, e.to_string());
                return None;
            }
            self.cache.insert(program.id, Compiled { pipeline, layout, size: program.size, array_size: program.array_size });
        }
        self.cache.get(&program.id)
    }

    /// Записывает в `encoder` проход шейдера в `view`. false, если программа не собралась.
    #[allow(clippy::too_many_arguments)]
    pub fn render(&mut self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, program: &ShaderProgram, uniforms: &[u8], arrays: &[u8], view: &wgpu::TextureView) -> bool {
        let Some(c) = self.compiled(device, program) else { return false };
        use wgpu::util::DeviceExt;
        let mut data = uniforms.to_vec();
        data.resize(c.size.max(16) as usize, 0);
        let mut array_data = arrays.to_vec();
        array_data.resize(c.array_size.max(16) as usize, 0);
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("mod uniforms"), contents: &data, usage: wgpu::BufferUsages::UNIFORM });
        let storage = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("mod arrays"), contents: &array_data, usage: wgpu::BufferUsages::STORAGE });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &c.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: storage.as_entire_binding() },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mod layer"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&c.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
        true
    }
}
