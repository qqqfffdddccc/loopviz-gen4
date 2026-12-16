// Собрано build.ts из packages/modules-builtin/src/hero/sky/planes.ts. Не править вручную.
// shim/three.ts
class Vector2 {
  x;
  y;
  constructor(x = 0, y = 0) {
    this.x = x;
    this.y = y;
  }
  set(x, y) {
    this.x = x;
    this.y = y;
    return this;
  }
}
class Vector4 {
  x;
  y;
  z;
  w;
  constructor(x = 0, y = 0, z = 0, w = 0) {
    this.x = x;
    this.y = y;
    this.z = z;
    this.w = w;
  }
  set(x, y, z, w) {
    this.x = x;
    this.y = y;
    this.z = z;
    this.w = w;
    return this;
  }
}
// ../../../packages/mod-api/src/math.ts
function clamp(value, min, max) {
  return Math.min(max, Math.max(min, value));
}
// shim/define-hero.ts
function floatUniform(value = 0) {
  return { value };
}
function loopPhase(bar, loopBars) {
  const cycles = bar / Math.max(1, Math.round(loopBars));
  return cycles - Math.floor(cycles);
}
var HERO_COORD = `
vec2 heroCoord() {
  return (vUv - vec2(0.5)) * vec2(uAspect, 1.0);
}
`;
function splitUniforms(fragment) {
  const defines = new Map;
  for (const m of fragment.matchAll(/#define\s+(\w+)\s+([\w.]+)/g))
    defines.set(m[1], m[2]);
  const types = {};
  const body = fragment.replace(/^[ \t]*uniform\s+(\w+)\s+(\w+)\s*(?:\[\s*(\w+)\s*\])?\s*;[ \t]*$/gm, (_all, type, name, size) => {
    types[name] = size ? `${type}[${defines.get(size) ?? size}]` : type;
    return "";
  });
  return { types, body };
}
function plain(v) {
  if (typeof v === "number" || typeof v === "boolean")
    return v;
  if (ArrayBuffer.isView(v))
    return Array.from(v);
  if (Array.isArray(v))
    return v.flatMap((x) => plain(x));
  if (v && typeof v === "object" && "x" in v) {
    const o = v;
    return [o.x, o.y, o.z, o.w].filter((c) => c !== undefined);
  }
  return 0;
}
function defineHero(spec) {
  const { types, body } = splitUniforms(spec.fragment);
  let instance = null;
  return defineMod({
    slot: "hero",
    name: spec.meta.name,
    params: spec.meta.params,
    shader: { fragment: HERO_COORD + body, uniforms: types },
    update(frame, values, size) {
      instance ??= spec.setup();
      instance.update(frame, values, { w: size.w, h: size.h, aspect: size.w / Math.max(1, size.h) });
      const out = {};
      for (const [name, u] of Object.entries(instance.uniforms))
        out[name] = plain(u.value);
      return out;
    }
  });
}

// ../../../packages/modules-builtin/src/hero/petal-motion.ts
var TAU = Math.PI * 2;
function hash01(index, salt) {
  let h = (Math.imul(index + 1, 2654435761) ^ Math.imul(salt + 1, 2246822507)) >>> 0;
  h ^= h >>> 16;
  h = Math.imul(h, 2146121005) >>> 0;
  h ^= h >>> 15;
  h = Math.imul(h, 2221713035) >>> 0;
  h ^= h >>> 16;
  return (h >>> 0) / 4294967296;
}

// ../../../packages/modules-builtin/src/hero/sky/planes-motion.ts
var MAX_PLANES = 12;
var LOOP_BEATS = 16;
var GOLDEN = 0.6180339887498949;
var NEAR_Z = 0.5;
var FAR_Z = 3;
var BAR_SHARE = 0.65;
var SHADE_SHARE = 0.4;
function smootherstep(x) {
  const t = Math.min(1, Math.max(0, x));
  return t * t * t * (t * (t * 6 - 15) + 10);
}
function fract(x) {
  return x - Math.floor(x);
}
function smooth(edge0, edge1, x) {
  const t = Math.min(1, Math.max(0, (x - edge0) / (edge1 - edge0)));
  return t * t * (3 - 2 * t);
}
function vanishingPoint(aspect) {
  return { x: 0.06 * aspect, y: 0.04 };
}
function planeLayout(beat, options) {
  const count = Math.round(Math.min(MAX_PLANES, Math.max(1, options.count)));
  const { aspect, softness, tilt, step, push } = options;
  const vp = vanishingPoint(aspect);
  const whole = Math.floor(beat);
  const frac = beat - whole;
  const eased = smootherstep(frac);
  const position = whole + frac + (eased - frac) * step;
  const slot = (whole % LOOP_BEATS + LOOP_BEATS) % LOOP_BEATS;
  const nextSlot = (slot + 1) % LOOP_BEATS;
  const layout = [];
  for (let i = 0;i < MAX_PLANES; i++) {
    const phase = fract(fract(i * GOLDEN + 0.13) + position / LOOP_BEATS + push);
    const z = FAR_Z * Math.pow(NEAR_Z / FAR_Z, phase);
    const scale = 1 / z;
    const shiftX = (mix(hash01(i * LOOP_BEATS + slot, 21), hash01(i * LOOP_BEATS + nextSlot, 21), eased) - 0.5) * 0.5 * step;
    const turn = (mix(hash01(i * LOOP_BEATS + slot, 22), hash01(i * LOOP_BEATS + nextSlot, 22), eased) - 0.5) * 0.26 * step;
    const sway = Math.sin(position / LOOP_BEATS * Math.PI * 2 + hash01(i, 5) * Math.PI * 2) * 0.06;
    const worldX = ((hash01(i, 1) * 2 - 1) * 0.62 + shiftX + sway) * aspect;
    const worldY = (hash01(i, 2) * 2 - 1) * 0.42;
    const bar = hash01(i, 3) < BAR_SHARE;
    const roll = hash01(i, 4);
    const hw0 = bar ? 0.025 + 0.07 * roll : 0.14 + 0.16 * roll;
    const hh0 = bar ? 0.32 + 0.38 * roll : 0.07 + 0.09 * roll;
    const cx = vp.x + worldX * scale;
    const cy = vp.y + worldY * scale;
    const fade = smooth(0, 0.2, phase) * (1 - smooth(0.7, 1, phase));
    const shaded = hash01(i, 6) < SHADE_SHARE;
    const base = softness * 0.016 + 0.003;
    layout.push({
      cx,
      cy,
      hw: hw0 * scale,
      hh: hh0 * scale,
      angle: tilt + (hash01(i, 7) - 0.5) * 0.22 + (cx - vp.x) * 0.16 + turn,
      soft: base * (0.55 + 0.45 * scale),
      intensity: i < count ? fade * (0.55 + 0.45 * hash01(i, 8)) : 0,
      tone: shaded ? 1 : 0,
      depth: phase
    });
  }
  return layout;
}
function mix(a, b, t) {
  return a + (b - a) * t;
}

// ../../../packages/modules-builtin/src/hero/sky/glsl.ts
var SKY_GLSL = `
// depth 0: бледное, почти белое небо; depth 1: глубокое дневное.
vec3 skyZenith(float depth) {
  vec3 pale = mix(vec3(0.96), uAccent, 0.5);
  vec3 deep = mix(pow(uAccent, vec3(2.4)), uAccent * uAccent, 0.25);
  float d = clamp(depth, 0.0, 1.0);
  return mix(pale, deep, d * (0.45 + 0.55 * d));
}

vec3 skyHorizon(float depth) {
  float d = clamp(depth, 0.0, 1.0);
  return mix(vec3(0.985), mix(vec3(1.0), uAccent, 0.55), 0.25 + 0.75 * d);
}

// y в координатах heroCoord (-0.5 внизу, 0.5 вверху).
vec3 skyGradient(float y, float depth) {
  float k = smoothstep(-0.6, 0.6, y);
  return mix(skyHorizon(depth), skyZenith(depth), k * k * (3.0 - 2.0 * k));
}

// Тень облака: серо-голубая, заметно темнее бледного неба, чтобы белые облака читались на любой глубине.
vec3 skyCloudShade(float depth) {
  vec3 grey = vec3(0.58, 0.65, 0.76);
  return mix(grey, uAccent * 0.62, 0.3) * (1.0 - 0.18 * clamp(depth, 0.0, 1.0));
}

// Освещённая часть облака: почти белая с каплей цвета свечения темы.
vec3 skyCloudLit() {
  return mix(vec3(1.0), uGlow, 0.08);
}
`;

// ../../../packages/modules-builtin/src/hero/sky/planes.ts
var LOOP_BARS = 4;
var FRAGMENT = `
${SKY_GLSL}
#define PLANES ${MAX_PLANES}
uniform vec4 uPlaneA[PLANES];
uniform vec4 uPlaneB[PLANES];
uniform vec2 uVp;
uniform float uDepth;
uniform float uGlowAmt;
uniform float uShimmer;
uniform float uPulse;
uniform float uTheta;

void main() {
  vec2 p = heroCoord();
  vec2 loop = vec2(cos(uTheta), sin(uTheta));

  vec3 col = skyGradient(p.y, uDepth);
  vec3 lit = mix(uGlow, vec3(1.0), 0.6);
  vec3 shade = mix(skyZenith(min(uDepth + 0.35, 1.0)), uAccent, 0.5);

  // Световая утечка: широкая диагональная полоса, медленно дышит по петле.
  vec2 leakDir = normalize(vec2(-0.62, 0.78));
  float leakK = (dot(p - uVp, leakDir) + 0.42) / 0.2;
  float leak = exp(-leakK * leakK) * (0.14 + 0.05 * loop.x);
  col = 1.0 - (1.0 - col) * (1.0 - lit * leak);

  // Пол с перспективной сеткой, уходящей к горизонту. Сдвиг ровно на целое число линий за петлю.
  float below = uVp.y - p.y;
  float floorK = smoothstep(0.0, 0.03, below);
  float fz = 0.1 / max(below, 1e-3);
  vec2 g = vec2((p.x - uVp.x) * fz * 2.2, fz * 1.6 - uTheta / TAU * 4.0);
  vec2 tri = abs(fract(g - 0.5) - 0.5);
  vec2 fw = max(fwidth(g), vec2(1e-4));
  vec2 gl = (1.0 - smoothstep(0.0, 1.0, tri / (fw * 1.3))) * (1.0 - smoothstep(0.25, 0.7, fw));
  float grid = max(gl.x, gl.y) * floorK * (1.0 - exp(-below * 14.0));
  col = mix(col, mix(skyHorizon(uDepth), lit, 0.45), floorK * smoothstep(0.0, 0.45, below) * 0.3);
  col = 1.0 - (1.0 - col) * (1.0 - lit * grid * 0.6);

  float rim = 0.0;
  for (int i = 0; i < PLANES; i++) {
    vec4 a = uPlaneA[i];
    vec4 b = uPlaneB[i];
    if (b.z <= 0.001) continue;

    vec2 d = p - a.xy;
    float c = cos(b.x);
    float s = sin(b.x);
    vec2 q = vec2(c * d.x + s * d.y, -s * d.x + c * d.y);
    vec2 e = abs(q) - a.zw;
    float sd = length(max(e, 0.0)) + min(max(e.x, e.y), 0.0);

    float soft = max(b.y, 1e-3);
    float body = 1.0 - smoothstep(-soft, soft, sd);
    // Плоскость ярче к стороне, обращённой к точке схода.
    float toward = -s * (uVp.x - a.x) + c * (uVp.y - a.y);
    float lean = 0.62 + 0.38 * smoothstep(-a.w, a.w, toward >= 0.0 ? q.y : -q.y);
    float k = body * lean * b.z;

    vec3 screened = 1.0 - (1.0 - col) * (1.0 - lit * k * 0.6);
    vec3 shaded = mix(col, shade, k * 0.55);
    col = mix(screened, shaded, b.w);

    rim += exp(-(sd * sd) / (soft * soft)) * b.z * (1.0 - b.w);
  }

  // Горизонт: пятно у точки схода и вытянутая полоса вдоль линии горизонта.
  vec2 h = p - uVp;
  float spot = exp(-dot(h, h) / 0.11);
  float band = exp(-(h.y * h.y) / 0.0016) * exp(-(h.x * h.x) / 0.55);
  vec3 horizonCol = mix(uGlow, vec3(1.0), 0.75);
  float glow = (spot * 0.6 + band * 0.4) * uGlowAmt;
  col = 1.0 - (1.0 - col) * (1.0 - horizonCol * clamp(glow, 0.0, 0.95));

  // Мерцание на кромках от верхов: шум замкнут по петле через вектор loop.
  float n = 0.5 + 0.5 * gnoise(p * 16.0 + loop * 1.4, 0.0);
  col += lit * rim * n * uShimmer * 0.5;

  col += lit * uPulse * 0.08 * (spot + 0.4 * band);

  float dither = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453);
  col += (dither - 0.5) / 255.0;
  gl_FragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
}
`;
var params2 = {
  depth: { kind: "slider", label: "ГЛУБИНА НЕБА", min: 0, max: 1, step: 0.01, default: 0.5 },
  count: { kind: "slider", label: "КОЛИЧЕСТВО ПЛОСКОСТЕЙ", min: 3, max: MAX_PLANES, step: 1, default: 9 },
  softness: { kind: "slider", label: "РАЗМЫТИЕ КРАЁВ", min: 0, max: 1, step: 0.01, default: 0.55 },
  tilt: { kind: "slider", label: "НАКЛОН, °", min: -45, max: 45, step: 1, default: 16 },
  step: { kind: "slider", label: "ШАГ НА ДОЛЕ", min: 0, max: 1, step: 0.01, default: 0.7 },
  reaction: { kind: "slider", label: "РЕАКЦИЯ НА МУЗЫКУ", min: 0, max: 1, step: 0.01, default: 0.6 }
};
var heroPlanes = defineHero({
  meta: { id: "builtin.hero.sky-planes", name: "LIGHT PLANES", params: params2 },
  fragment: FRAGMENT,
  setup() {
    const uniforms = {
      uPlaneA: { value: Array.from({ length: MAX_PLANES }, () => new Vector4) },
      uPlaneB: { value: Array.from({ length: MAX_PLANES }, () => new Vector4) },
      uVp: { value: new Vector2 },
      uDepth: floatUniform(0.35),
      uGlowAmt: floatUniform(),
      uShimmer: floatUniform(),
      uPulse: floatUniform(),
      uTheta: floatUniform()
    };
    return {
      uniforms,
      update: (frame, values, view) => {
        const { rms, bands, onset } = frame.audio;
        const react = values.reaction;
        const lows = clamp(((bands[0] ?? 0) + (bands[1] ?? 0)) / 2, 0, 1);
        const highs = clamp(((bands[5] ?? 0) + (bands[6] ?? 0) + (bands[7] ?? 0)) / 3, 0, 1);
        const planes = planeLayout(frame.beat, {
          aspect: view.aspect,
          count: values.count,
          softness: values.softness,
          tilt: values.tilt * Math.PI / 180,
          step: values.step,
          push: lows * 0.03 * react
        });
        planes.forEach((plane, i) => {
          uniforms.uPlaneA.value[i]?.set(plane.cx, plane.cy, plane.hw, plane.hh);
          uniforms.uPlaneB.value[i]?.set(plane.angle, plane.soft, plane.intensity, plane.tone);
        });
        const vp = vanishingPoint(view.aspect);
        uniforms.uVp.value.set(vp.x, vp.y);
        uniforms.uDepth.value = values.depth;
        uniforms.uGlowAmt.value = 0.5 + react * (0.55 * clamp(rms * 1.4, 0, 1) + 0.15 * onset);
        uniforms.uShimmer.value = react * highs * 1.4 + 0.08;
        uniforms.uPulse.value = react * onset;
        uniforms.uTheta.value = loopPhase(frame.bar, LOOP_BARS) * Math.PI * 2;
      }
    };
  }
});

// .gen/sky-planes.ts
var sky_planes_default = heroPlanes;
export {
  sky_planes_default as default
};
