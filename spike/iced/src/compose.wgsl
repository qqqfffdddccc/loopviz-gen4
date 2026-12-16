// Нативный compositor LoopViz: слоты -> (цвет, маска свечения) -> bloom -> финальный проход -> yuv420p.
// Порт packages/engine/src/compositor.ts, feather-material.ts и post/shaders.ts. Всё до финала в линейном float.

// ---------- полноэкранный треугольник ----------
struct FsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> FsOut {
  let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
  let y = f32(vi & 2u) * 2.0 - 1.0;
  var o: FsOut;
  o.pos = vec4<f32>(x, y, 0.0, 1.0);
  // uv: (0,0) в левом верхнем углу, как строки текстур wgpu.
  o.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
  return o;
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
  return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

fn encode_srgb(c0: vec3<f32>) -> vec3<f32> {
  let c = clamp(c0, vec3<f32>(0.0), vec3<f32>(1.0));
  return select(1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055, c * 12.92, c < vec3<f32>(0.0031308));
}

// ---------- слоты ----------
struct Quad {
  rect: vec4<f32>,    // x, y, w, h в пикселях кадра
  frame: vec4<f32>,   // W, H, сила свечения слота, 1 если текстура sRGB (vello)
  feather: vec4<f32>, // верх, низ: доли высоты зоны
};

@group(0) @binding(0) var<uniform> quad: Quad;
@group(0) @binding(1) var slot_tex: texture_2d<f32>;
@group(0) @binding(2) var lin: sampler;

struct QuadOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
};

@vertex
fn vs_quad(@builtin(vertex_index) vi: u32) -> QuadOut {
  let corner = vec2<f32>(f32(vi & 1u), f32((vi >> 1u) & 1u));
  let px = quad.rect.xy + corner * quad.rect.zw;
  var o: QuadOut;
  o.pos = vec4<f32>(px.x / quad.frame.x * 2.0 - 1.0, 1.0 - px.y / quad.frame.y * 2.0, 0.0, 1.0);
  o.uv = corner;
  return o;
}

struct SceneOut {
  @location(0) color: vec4<f32>,
  @location(1) glow: vec4<f32>,
};

// Один проход пишет и цвет на бумаге, и маску свечения (тот же слой с силой свечения слота).
@fragment
fn fs_quad(in: QuadOut) -> SceneOut {
  var c = textureSample(slot_tex, lin, in.uv);
  if (quad.frame.w > 0.5) {
    c = vec4<f32>(srgb_to_linear(c.rgb), c.a);
  }
  // Растушёвка краёв зоны у соседей (feather-material.ts): uv.y = 0 сверху.
  let from_bottom = 1.0 - in.uv.y;
  let fade_top = select(1.0, 1.0 - smoothstep(1.0 - quad.feather.x, 1.0, from_bottom), quad.feather.x > 0.0);
  let fade_bottom = select(1.0, smoothstep(0.0, quad.feather.y, from_bottom), quad.feather.y > 0.0);
  let a = c.a * fade_top * fade_bottom;
  var o: SceneOut;
  o.color = vec4<f32>(c.rgb * a, a);
  let g = quad.frame.z;
  o.glow = vec4<f32>(c.rgb * a * g, a * g);
  return o;
}

// ---------- bloom ----------
struct Bloom {
  texel: vec2<f32>,
  weight: f32,
  low_weight: f32,
  prefilter: f32,
};

@group(0) @binding(0) var<uniform> bloom: Bloom;
@group(0) @binding(1) var src_a: texture_2d<f32>;
@group(0) @binding(2) var src_b: texture_2d<f32>;
@group(0) @binding(3) var lin_b: sampler;

// Ключ свечения: насыщенные яркие цвета. Бумага и чернила дают 0.
fn glow_key(c: vec3<f32>) -> f32 {
  let mx = max(c.r, max(c.g, c.b));
  let sat = (mx - min(c.r, min(c.g, c.b))) / max(mx, 1e-4);
  return smoothstep(0.22, 0.6, sat) * smoothstep(0.18, 0.5, mx);
}

fn fetch(uv: vec2<f32>) -> f32 {
  let s = textureSampleLevel(src_a, lin_b, uv, 0.0);
  if (bloom.prefilter > 0.5) {
    if (s.a < 1e-4) { return 0.0; }
    return s.a * glow_key(s.rgb / s.a);
  }
  return s.r;
}

// 13 выборок Jimenez: стабильный даунсэмпл без мерцания.
@fragment
fn fs_down(in: FsOut) -> @location(0) vec4<f32> {
  let t = bloom.texel;
  let uv = in.uv;
  let a = fetch(uv + t * vec2<f32>(-2.0, 2.0));
  let b = fetch(uv + t * vec2<f32>(0.0, 2.0));
  let c = fetch(uv + t * vec2<f32>(2.0, 2.0));
  let d = fetch(uv + t * vec2<f32>(-2.0, 0.0));
  let e = fetch(uv);
  let f = fetch(uv + t * vec2<f32>(2.0, 0.0));
  let g = fetch(uv + t * vec2<f32>(-2.0, -2.0));
  let h = fetch(uv + t * vec2<f32>(0.0, -2.0));
  let i = fetch(uv + t * vec2<f32>(2.0, -2.0));
  let j = fetch(uv + t * vec2<f32>(-1.0, 1.0));
  let k = fetch(uv + t * vec2<f32>(1.0, 1.0));
  let l = fetch(uv + t * vec2<f32>(-1.0, -1.0));
  let m = fetch(uv + t * vec2<f32>(1.0, -1.0));
  let v = e * 0.125 + (a + c + g + i) * 0.03125 + (b + d + f + h) * 0.0625 + (j + k + l + m) * 0.125;
  return vec4<f32>(v, 0.0, 0.0, 1.0);
}

// Тент 3x3 по меньшему уровню (src_a) плюс текущий уровень (src_b) с весом.
@fragment
fn fs_up(in: FsOut) -> @location(0) vec4<f32> {
  let t = bloom.texel;
  let uv = in.uv;
  let s = textureSampleLevel(src_a, lin_b, uv + t * vec2<f32>(-1.0, 1.0), 0.0).r
    + 2.0 * textureSampleLevel(src_a, lin_b, uv + t * vec2<f32>(0.0, 1.0), 0.0).r
    + textureSampleLevel(src_a, lin_b, uv + t * vec2<f32>(1.0, 1.0), 0.0).r
    + 2.0 * textureSampleLevel(src_a, lin_b, uv + t * vec2<f32>(-1.0, 0.0), 0.0).r
    + 4.0 * textureSampleLevel(src_a, lin_b, uv, 0.0).r
    + 2.0 * textureSampleLevel(src_a, lin_b, uv + t * vec2<f32>(1.0, 0.0), 0.0).r
    + textureSampleLevel(src_a, lin_b, uv + t * vec2<f32>(-1.0, -1.0), 0.0).r
    + 2.0 * textureSampleLevel(src_a, lin_b, uv + t * vec2<f32>(0.0, -1.0), 0.0).r
    + textureSampleLevel(src_a, lin_b, uv + t * vec2<f32>(1.0, -1.0), 0.0).r;
  let v = s / 16.0 * bloom.low_weight + textureSampleLevel(src_b, lin_b, uv, 0.0).r * bloom.weight;
  return vec4<f32>(v, 0.0, 0.0, 1.0);
}

// ---------- финальный проход ----------
struct Final {
  glow_color: vec4<f32>, // rgb, сила bloom
  ink: vec4<f32>,        // rgb, виньетка
  grain: vec4<f32>,      // амплитуда, ячейка, seed, 1 если цель sRGB-формата (кодировать не нужно)
};

@group(0) @binding(0) var<uniform> fin: Final;
@group(0) @binding(1) var scene_tex: texture_2d<f32>;
@group(0) @binding(2) var bloom_tex: texture_2d<f32>;
@group(0) @binding(3) var lin_f: sampler;
// Оверлей (текст) кладётся после ореола и тонирования: в движке он шёл в сцену до bloom,
// и ореол неба высветлял середины тёмных букв (полые буквы заголовка на светлом небе).
@group(0) @binding(4) var overlay_tex: texture_2d<f32>;

fn pcg(v: u32) -> u32 {
  let s = v * 747796405u + 2891336453u;
  let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
  return (w >> 22u) ^ w;
}

fn rnd(p: vec2<u32>, seed: u32) -> f32 {
  return f32(pcg(p.x + pcg(p.y + pcg(seed)))) / 4294967295.0;
}

fn tri(p: vec2<u32>, seed: u32) -> f32 {
  return rnd(p, seed) + rnd(p, seed ^ 0x68E31DA4u) - 1.0;
}

fn grain_noise(frag: vec2<f32>, cell: f32, seed: u32) -> f32 {
  if (cell <= 1.0) { return tri(vec2<u32>(frag), seed); }
  let p = frag / cell;
  let i = vec2<u32>(floor(p));
  var f = fract(p);
  f = f * f * (3.0 - 2.0 * f);
  let a = tri(i, seed);
  let b = tri(i + vec2<u32>(1u, 0u), seed);
  let c = tri(i + vec2<u32>(0u, 1u), seed);
  let d = tri(i + vec2<u32>(1u, 1u), seed);
  return mix(mix(a, b, f.x), mix(c, d, f.x), f.y) * 1.5;
}

@fragment
fn fs_final(in: FsOut) -> @location(0) vec4<f32> {
  var c = textureSampleLevel(scene_tex, lin_f, in.uv, 0.0).rgb;
  let halo = (1.0 - exp(-textureSampleLevel(bloom_tex, lin_f, in.uv, 0.0).r * fin.glow_color.w)) * (1.0 - 0.85 * glow_key(c));
  c = mix(c, fin.glow_color.rgb, halo);
  let luma = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
  c = mix(c, max(c, fin.ink.rgb), (1.0 - smoothstep(0.0, 0.2, luma)) * 0.7);
  let r = length((in.uv - 0.5) * 2.0) * 0.7071;
  c *= 1.0 - fin.ink.w * 0.2 * smoothstep(0.45, 1.0, r);
  let o = textureSampleLevel(overlay_tex, lin_f, in.uv, 0.0);
  c = c * (1.0 - o.a) + srgb_to_linear(o.rgb) * o.a;
  var s = encode_srgb(c);
  // Зерно и дизеринг в координатах кадра снизу вверх, как gl_FragCoord в WebGL.
  let frag = vec2<f32>(floor(in.pos.x), floor((1.0 - in.uv.y) * f32(textureDimensions(scene_tex).y)));
  let n = grain_noise(frag, fin.grain.y, u32(fin.grain.z));
  let lum = dot(s, vec3<f32>(0.2126, 0.7152, 0.0722));
  let tone = mix(1.0, 0.55, smoothstep(0.6, 1.0, lum));
  s += n * (fin.grain.x * tone + 1.0 / 255.0);
  s = clamp(s, vec3<f32>(0.0), vec3<f32>(1.0));
  // Цель экрана с форматом *Srgb сама кодирует: отдаём линейное значение закодированного результата.
  if (fin.grain.w > 0.5) {
    s = srgb_to_linear(s);
  }
  return vec4<f32>(s, 1.0);
}

// ---------- yuv420p для ffmpeg ----------
// Цель R8Unorm шириной W и высотой 1.5H: строки 0..H-1 — Y, дальше плоскость U (H/4 строк по W байт), затем V.
// BT.709 limited range, вход — sRGB-кодированный кадр.
@group(0) @binding(0) var rgb_tex: texture_2d<f32>;

fn rgb_at(x: i32, y: i32) -> vec3<f32> {
  return textureLoad(rgb_tex, vec2<i32>(x, y), 0).rgb;
}

fn to_unorm(code: f32) -> f32 {
  return floor(clamp(code, 0.0, 255.0) + 0.5) / 255.0;
}

@fragment
fn fs_yuv(in: FsOut) -> @location(0) vec4<f32> {
  let dims = vec2<i32>(textureDimensions(rgb_tex));
  let w = dims.x;
  let h = dims.y;
  let p = vec2<i32>(in.pos.xy);
  if (p.y < h) {
    let y = 16.0 + 219.0 * dot(rgb_at(p.x, p.y), vec3<f32>(0.2126, 0.7152, 0.0722));
    return vec4<f32>(to_unorm(y), 0.0, 0.0, 1.0);
  }
  let row = p.y - h;
  let plane_rows = h / 4;
  let is_v = row >= plane_rows;
  let offset = (row - select(0, plane_rows, is_v)) * w + p.x;
  let cw = w / 2;
  let cy = offset / cw;
  let cx = offset - cy * cw;
  let avg = 0.25 * (rgb_at(2 * cx, 2 * cy) + rgb_at(2 * cx + 1, 2 * cy) + rgb_at(2 * cx, 2 * cy + 1) + rgb_at(2 * cx + 1, 2 * cy + 1));
  let k = select(vec3<f32>(-0.114572, -0.385428, 0.5), vec3<f32>(0.5, -0.454153, -0.045847), is_v);
  return vec4<f32>(to_unorm(128.0 + 224.0 * dot(avg, k)), 0.0, 0.0, 1.0);
}
