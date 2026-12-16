//! Шейдерные моды: GLSL-фрагмент мода + пролог приложения -> naga -> WGSL. Блок uniform строится из объявления мода,
//! смещения полей берутся из модуля naga (std140). Здесь только перевод и упаковка; конвейер wgpu строит рендер.

use std::hash::{Hash, Hasher};

use loopviz_core::theme::Theme;
use naga::front::glsl::{Frontend, Options};
use naga::valid::{Capabilities, ValidationFlags, Validator};
use serde_json::Value;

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

/// Поле данных мода: смещение в байтах и длина массива. Массивы лежат в storage-буфере (std430, шаг 4 байта),
/// остальное — в uniform: naga не даёт массивам float шаг 16, которого wgpu требует от uniform.
#[derive(Debug, Clone)]
pub struct Field {
    pub name: String,
    pub offset: u32,
    /// Число элементов массива (None для одиночного значения).
    pub array: Option<usize>,
    /// Компонент в элементе (1 для float, 4 для vec4).
    pub components: usize,
    /// Шаг элемента массива в байтах.
    pub stride: u32,
}

/// Готовая к рендеру программа мода.
#[derive(Debug)]
pub struct ShaderProgram {
    /// Хеш исходника: по нему рендер кеширует конвейер.
    pub id: u64,
    pub wgsl: String,
    /// binding 0: uniform-блок.
    pub fields: Vec<Field>,
    pub size: u64,
    /// binding 1: storage-буфер с массивами.
    pub array_fields: Vec<Field>,
    pub array_size: u64,
}

/// GLSL мода с прологом приложения: vUv, цвета темы, uAspect, TAU, шум.
pub fn glsl_source(fragment: &str, uniforms: &[(String, String)]) -> String {
    let mut block = String::new();
    let mut arrays = String::new();
    for (name, ty) in HOST_UNIFORMS.iter().map(|(n, t)| (n.to_string(), t.to_string())).chain(uniforms.iter().cloned()) {
        match ty.strip_suffix(']').and_then(|t| t.split_once('[')) {
            Some((base, n)) => arrays.push_str(&format!("  {base} {name}[{n}];\n")),
            None => block.push_str(&format!("  {ty} {name};\n")),
        }
    }
    if arrays.is_empty() {
        arrays.push_str("  float lv_unused;\n");
    }
    format!(
        "#version 450\nlayout(location = 0) in vec2 vUv;\nlayout(location = 0) out vec4 lv_FragColor;\n#define gl_FragColor lv_FragColor\n#define TAU 6.28318530718\nlayout(set = 0, binding = 0) uniform LoopViz {{\n{block}}};\nlayout(std430, set = 0, binding = 1) readonly buffer LoopVizArrays {{\n{arrays}}};\n{NOISE_GLSL}\n{fragment}\n"
    )
}

fn struct_fields(module: &naga::Module, space: impl Fn(naga::AddressSpace) -> bool) -> Result<(Vec<Field>, u64), String> {
    let (_, var) = module.global_variables.iter().find(|(_, v)| space(v.space)).ok_or("нет блока данных")?;
    let naga::TypeInner::Struct { members, span } = &module.types[var.ty].inner else {
        return Err("блок данных не структура".into());
    };
    let fields = members
        .iter()
        .map(|m| {
            let comps = |inner: &naga::TypeInner| match inner {
                naga::TypeInner::Vector { size, .. } => *size as usize,
                _ => 1,
            };
            let (array, components, stride) = match &module.types[m.ty].inner {
                naga::TypeInner::Array { base, size: naga::ArraySize::Constant(n), stride } => (Some(n.get() as usize), comps(&module.types[*base].inner), *stride),
                other => (None, comps(other), 0),
            };
            Field { name: m.name.clone().unwrap_or_default(), offset: m.offset, array, components, stride }
        })
        .collect();
    Ok((fields, (*span as u64).div_ceil(16).max(1) * 16))
}

impl ShaderProgram {
    pub fn compile(fragment: &str, uniforms: &[(String, String)]) -> Result<ShaderProgram, String> {
        let src = glsl_source(fragment, uniforms);
        let module = Frontend::default()
            .parse(&Options::from(naga::ShaderStage::Fragment), &src)
            .map_err(|e| e.errors.iter().map(|e| e.kind.to_string()).collect::<Vec<_>>().join("; "))?;
        let info = Validator::new(ValidationFlags::all(), Capabilities::all()).validate(&module).map_err(|e| format!("{e:?}"))?;
        let wgsl = naga::back::wgsl::write_string(&module, &info, naga::back::wgsl::WriterFlags::empty()).map_err(|e| e.to_string())?;
        let (fields, size) = struct_fields(&module, |s| s == naga::AddressSpace::Uniform)?;
        let (array_fields, array_size) = struct_fields(&module, |s| matches!(s, naga::AddressSpace::Storage { .. }))?;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        src.hash(&mut h);
        Ok(ShaderProgram { id: h.finish(), wgsl, fields, size, array_fields, array_size })
    }

    /// Пакует значения: uniform приложения из темы, остальные из ответа `update` мода.
    /// Возвращает байты uniform-блока и storage-буфера с массивами.
    pub fn pack(&self, values: &Value, theme: &Theme, aspect: f32) -> (Vec<u8>, Vec<u8>) {
        let value = |name: &str| -> Vec<f32> {
            match name {
                "uInk" => theme.ink.to_vec(),
                "uAccent" => theme.accent.to_vec(),
                "uGlow" => theme.accent_glow.to_vec(),
                "uBg" => theme.bg.to_vec(),
                "uAspect" => vec![aspect],
                name => match &values[name] {
                    Value::Array(a) => a.iter().map(|v| v.as_f64().unwrap_or(0.0) as f32).collect(),
                    Value::Bool(b) => vec![if *b { 1.0 } else { 0.0 }],
                    v => vec![v.as_f64().unwrap_or(0.0) as f32],
                },
            }
        };
        let write = |fields: &[Field], size: u64| {
            let mut bytes = vec![0u8; size as usize];
            for f in fields {
                let nums = value(&f.name);
                let (elements, stride) = match f.array {
                    Some(n) => (n, f.stride as usize),
                    None => (1, 0),
                };
                // Значения идут подряд: элемент за элементом по `components` чисел.
                for e in 0..elements {
                    for c in 0..f.components {
                        let Some(v) = nums.get(e * f.components + c) else { break };
                        let o = f.offset as usize + e * stride + c * 4;
                        if o + 4 <= bytes.len() {
                            bytes[o..o + 4].copy_from_slice(&v.to_le_bytes());
                        }
                    }
                }
            }
            bytes
        };
        (write(&self.fields, self.size), write(&self.array_fields, self.array_size))
    }
}
