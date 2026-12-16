//! Шейдерные моды v2: GLSL-фрагмент мода + пролог приложения -> naga -> WGSL -> wgpu, рендер вне окна в Rgba32Float.
//! Блок uniform генерируется из объявления мода, смещения полей берутся из модуля naga (std140).

use iced::wgpu;
use naga::front::glsl::{Frontend, Options};
use naga::valid::{Capabilities, ValidationFlags, Validator};

/// Uniform приложения, которые получает любой шейдерный мод.
const HOST_UNIFORMS: [(&str, &str); 5] = [("uInk", "vec3"), ("uAccent", "vec3"), ("uGlow", "vec3"), ("uBg", "vec3"), ("uAspect", "float")];

const NOISE_GLSL: &str = r#"
vec2 hash22(vec2 p) {
  vec3 q = fract(vec3(p.xyx) * vec3(0.1031, 0.1030, 0.0973));
  q += dot(q, q.yzx + 33.33);
  return fract((q.xx + q.yz) * q.zy);
}
float hash12(vec2 p) {
  vec3 q = fract(vec3(p.xyx) * 0.1031);
  q += dot(q, q.yzx + 33.33);
  return fract((q.x + q.y) * q.z);
}
float gnoise(vec2 p, float perY) {
  vec2 i = floor(p);
  vec2 f = fract(p);
  vec2 u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
  float y0 = i.y;
  float y1 = i.y + 1.0;
  if (perY > 0.0) {
    y0 = mod(y0, perY);
    y1 = mod(y1, perY);
  }
  vec2 g00 = hash22(vec2(i.x, y0)) * 2.0 - 1.0;
  vec2 g10 = hash22(vec2(i.x + 1.0, y0)) * 2.0 - 1.0;
  vec2 g01 = hash22(vec2(i.x, y1)) * 2.0 - 1.0;
  vec2 g11 = hash22(vec2(i.x + 1.0, y1)) * 2.0 - 1.0;
  float n00 = dot(g00, f);
  float n10 = dot(g10, f - vec2(1.0, 0.0));
  float n01 = dot(g01, f - vec2(0.0, 1.0));
  float n11 = dot(g11, f - vec2(1.0, 1.0));
  return mix(mix(n00, n10, u.x), mix(n01, n11, u.x), u.y) * 1.6;
}
float fbm(vec2 p, float perY, int octaves) {
  float sum = 0.0;
  float amp = 0.5;
  float norm = 0.0;
  for (int i = 0; i < 5; i++) {
    if (i >= octaves) break;
    sum += amp * gnoise(p, perY);
    norm += amp;
    p = p * 2.0 + vec2(31.7, 11.0);
    perY *= 2.0;
    amp *= 0.5;
  }
  return sum / norm;
}
vec2 rot2(vec2 p, float a) {
  float c = cos(a);
  float s = sin(a);
  return vec2(c * p.x - s * p.y, s * p.x + c * p.y);
}
"#;

const VERTEX_WGSL: &str = r#"
struct VsOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn main(@builtin(vertex_index) vi: u32) -> VsOut {
  let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
  let y = f32(vi & 2u) * 2.0 - 1.0;
  var o: VsOut;
  o.pos = vec4<f32>(x, y, 0.0, 1.0);
  o.uv = vec2<f32>(x, y) * 0.5 + 0.5;
  return o;
}
"#;

/// Поле блока uniform: смещение в байтах, тип и длина массива.
struct Field {
    name: String,
    offset: u32,
    ty: String,
    len: usize,
}

pub struct ShaderMod {
    pipeline: wgpu::RenderPipeline,
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    fields: Vec<Field>,
    size: u64,
    pub wgsl_lines: usize,
}

/// Собирает GLSL мода с прологом приложения.
pub fn glsl_source(fragment: &str, uniforms: &[(String, String)]) -> String {
    let mut block = String::new();
    for (name, ty) in HOST_UNIFORMS.iter().map(|(n, t)| (n.to_string(), t.to_string())).chain(uniforms.iter().cloned()) {
        match ty.strip_suffix(']').and_then(|t| t.split_once('[')) {
            Some((base, n)) => block.push_str(&format!("  {base} {name}[{n}];\n")),
            None => block.push_str(&format!("  {ty} {name};\n")),
        }
    }
    format!(
        "#version 450\nlayout(location = 0) in vec2 vUv;\nlayout(location = 0) out vec4 lv_FragColor;\n#define gl_FragColor lv_FragColor\n#define TAU 6.28318530718\nlayout(set = 0, binding = 0) uniform LoopViz {{\n{block}}};\n{NOISE_GLSL}\n{fragment}\n"
    )
}

/// GLSL -> модуль naga, WGSL и раскладка блока uniform.
fn translate(src: &str) -> Result<(String, Vec<Field>, u64), String> {
    let module = Frontend::default()
        .parse(&Options::from(naga::ShaderStage::Fragment), src)
        .map_err(|e| e.errors.iter().map(|e| e.kind.to_string()).collect::<Vec<_>>().join("; "))?;
    let info = Validator::new(ValidationFlags::all(), Capabilities::all()).validate(&module).map_err(|e| format!("{e:?}"))?;
    let wgsl = naga::back::wgsl::write_string(&module, &info, naga::back::wgsl::WriterFlags::empty()).map_err(|e| e.to_string())?;
    let (_, var) = module
        .global_variables
        .iter()
        .find(|(_, v)| v.space == naga::AddressSpace::Uniform)
        .ok_or("нет блока uniform")?;
    let naga::TypeInner::Struct { members, span } = &module.types[var.ty].inner else {
        return Err("блок uniform не структура".into());
    };
    let fields = members
        .iter()
        .map(|m| {
            let (ty, len) = match &module.types[m.ty].inner {
                naga::TypeInner::Scalar(_) => ("float".to_string(), 1),
                naga::TypeInner::Vector { size, .. } => (format!("vec{}", *size as u8), 1),
                naga::TypeInner::Array { size: naga::ArraySize::Constant(n), .. } => ("float[]".to_string(), n.get() as usize),
                other => (format!("{other:?}"), 1),
            };
            Field { name: m.name.clone().unwrap_or_default(), offset: m.offset, ty, len }
        })
        .collect();
    Ok((wgsl, fields, (*span as u64).div_ceil(16) * 16))
}

impl ShaderMod {
    pub fn new(device: &wgpu::Device, fragment: &str, uniforms: &[(String, String)]) -> Result<ShaderMod, String> {
        let (wgsl, fields, size) = translate(&glsl_source(fragment, uniforms))?;
        let wgsl_lines = wgsl.lines().count();
        let fs = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("mod fs"), source: wgpu::ShaderSource::Wgsl(wgsl.into()) });
        let vs = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("mod vs"), source: wgpu::ShaderSource::Wgsl(VERTEX_WGSL.into()) });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mod uniforms"),
            size,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[&layout], push_constant_ranges: &[] });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mod"),
            layout: Some(&pl),
            vertex: wgpu::VertexState { module: &vs, entry_point: Some("main"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &fs,
                entry_point: Some("main"),
                targets: &[Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::Rgba32Float, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        Ok(ShaderMod { pipeline, buffer, bind_group, fields, size, wgsl_lines })
    }

    /// Пакует значения: uniform приложения из темы кадра, остальные из ответа `update`.
    pub fn pack(&self, frame: &serde_json::Value, values: &serde_json::Value, aspect: f32) -> Vec<u8> {
        let mut bytes = vec![0u8; self.size as usize];
        let theme = &frame["theme"];
        for f in &self.fields {
            let src = match f.name.as_str() {
                "uInk" => theme["ink"].clone(),
                "uAccent" => theme["accent"].clone(),
                "uGlow" => theme["accentGlow"].clone(),
                "uBg" => theme["bg"].clone(),
                "uAspect" => serde_json::json!(aspect),
                name => values[name].clone(),
            };
            let nums: Vec<f32> = match &src {
                serde_json::Value::Array(a) => a.iter().map(|v| v.as_f64().unwrap_or(0.0) as f32).collect(),
                v => vec![v.as_f64().unwrap_or(0.0) as f32],
            };
            // Элементы массива в std140 идут с шагом 16 байт.
            let stride = if f.ty == "float[]" { 16 } else { 4 };
            let count = if f.ty == "float[]" { f.len } else { nums.len() };
            for (i, v) in nums.iter().take(count).enumerate() {
                let o = f.offset as usize + i * stride;
                bytes[o..o + 4].copy_from_slice(&v.to_le_bytes());
            }
        }
        bytes
    }

    /// Рендер в текстуру w x h и чтение float RGBA, строки сверху вниз.
    pub fn render(&self, device: &wgpu::Device, queue: &wgpu::Queue, uniforms: &[u8], w: u32, h: u32) -> Vec<f32> {
        queue.write_buffer(&self.buffer, 0, uniforms);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let row = (w * 16).div_ceil(256) * 256;
        let out = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &out,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        queue.submit([encoder.finish()]);
        let slice = out.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = slice.get_mapped_range();
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            let line = &data[y * row as usize..y * row as usize + w as usize * 16];
            pixels.extend(line.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())));
        }
        drop(data);
        out.unmap();
        pixels
    }
}
