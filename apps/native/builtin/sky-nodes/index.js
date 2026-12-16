// Собрано build.ts из packages/modules-builtin/src/hero/sky/nodes.ts. Не править вручную.
// shim/three.ts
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

// ../../../packages/modules-builtin/src/hero/ring-schedule.ts
var LOOKBACK_SEC = 0.05;
var MIN_GAP_SEC = 0.12;
var ABSOLUTE_FLUX_FLOOR = 0.015;
function extractOnsets(peaks, durationSec, sensitivity) {
  const count = Math.floor(peaks.length / 2);
  if (count < 8 || !(durationSec > 0))
    return [];
  const env = new Float32Array(count);
  for (let i = 0;i < count; i++) {
    env[i] = Math.max(Math.abs(peaks[2 * i] ?? 0), Math.abs(peaks[2 * i + 1] ?? 0));
  }
  const perSec = count / durationSec;
  const lookback = Math.max(2, Math.round(LOOKBACK_SEC * perSec));
  const gap = Math.max(2, Math.round(MIN_GAP_SEC * perSec));
  const prefix = new Float64Array(count + 1);
  for (let i = 0;i < count; i++)
    prefix[i + 1] = (prefix[i] ?? 0) + (env[i] ?? 0);
  const flux = new Float32Array(count);
  let maxFlux = 0;
  for (let i = 0;i < count; i++) {
    const from = Math.max(0, i - lookback);
    const mean = i > from ? ((prefix[i] ?? 0) - (prefix[from] ?? 0)) / (i - from) : 0;
    const value = Math.max(0, (env[i] ?? 0) - mean);
    flux[i] = value;
    if (value > maxFlux)
      maxFlux = value;
  }
  if (maxFlux <= ABSOLUTE_FLUX_FLOOR)
    return [];
  const k = Math.min(1, Math.max(0, sensitivity));
  const threshold = Math.max(ABSOLUTE_FLUX_FLOOR, maxFlux * (0.55 - 0.45 * k));
  const onsets = [];
  let last = -Infinity;
  for (let i = 0;i < count; i++) {
    const value = flux[i] ?? 0;
    if (value < threshold)
      continue;
    let isPeak = true;
    for (let j = Math.max(0, i - gap);j <= Math.min(count - 1, i + gap); j++) {
      const other = flux[j] ?? 0;
      if (other > value || other === value && j < i) {
        isPeak = false;
        break;
      }
    }
    if (!isPeak || i - last < gap)
      continue;
    last = i;
    onsets.push({ time: i / perSec, strength: Math.min(1, value / maxFlux) });
  }
  return onsets;
}
function estimateDuration(sourceSec, progress) {
  if (!(progress > 0.000001) || progress >= 1)
    return null;
  return Math.round(sourceSec / progress * 1000) / 1000;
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

// ../../../packages/modules-builtin/src/hero/sky/nodes-motion.ts
var MAX_NODES = 48;
var MAX_BOXES = 24;
var MAX_LINKS = 32;
var TAU2 = Math.PI * 2;
var GOLDEN_X = 0.7548776662466927;
var GOLDEN_Y = 0.5698402909980532;
var ID_PERIOD_BEATS = 16;
var SLOT_PERIODS = [4, 8, 2, 8, 4, 8];
var SPECTRUM_HIGH_FROM = 34;
var SPECTRUM_BINS = 64;
var BOX_LIFE_SEC = 1.9;
function fract(value) {
  return value - Math.floor(value);
}
function smooth(edge0, edge1, x) {
  const k = Math.min(1, Math.max(0, (x - edge0) / (edge1 - edge0)));
  return k * k * (3 - 2 * k);
}
function nodeSeeds(count) {
  const seeds = [];
  const total = Math.min(MAX_NODES, Math.max(0, Math.round(count)));
  for (let i = 0;i < total; i++) {
    seeds.push({
      index: i,
      x01: fract(0.5 + (i + 1) * GOLDEN_X + (hash01(i, 21) - 0.5) * 0.1),
      y01: fract(0.5 + (i + 1) * GOLDEN_Y + (hash01(i, 22) - 0.5) * 0.1),
      depth: hash01(i, 1),
      sizeRoll: hash01(i, 2),
      boxable: hash01(i, 3) < 0.55,
      phaseX: hash01(i, 4),
      phaseY: hash01(i, 5),
      harmonicX: hash01(i, 6) < 0.7 ? 1 : 2,
      harmonicY: hash01(i, 7) < 0.7 ? 1 : 2,
      swayX: 0.5 + hash01(i, 8),
      swayY: 0.5 + hash01(i, 9),
      twinkleBin: SPECTRUM_HIGH_FROM + Math.floor(hash01(i, 10) * (SPECTRUM_BINS - SPECTRUM_HIGH_FROM)),
      twinklePhase: hash01(i, 11),
      glowRoll: hash01(i, 12),
      boxW: 0.85 + 0.3 * hash01(i, 13),
      boxH: 0.85 + 0.3 * hash01(i, 14),
      ticks: hash01(i, 15) < 0.45
    });
  }
  return seeds;
}
function nodeState(seed, phase, options) {
  const { aspect, drift } = options;
  const amp = drift * 0.05 * (0.5 + 0.8 * seed.depth);
  const x = (seed.x01 - 0.5) * aspect + amp * seed.swayX * Math.sin(TAU2 * (seed.harmonicX * phase + seed.phaseX));
  const y = (seed.y01 - 0.5) * 1.04 + amp * 0.8 * seed.swayY * Math.sin(TAU2 * (seed.harmonicY * phase + seed.phaseY));
  const radius = (0.0035 + 0.011 * seed.sizeRoll) * (0.55 + 0.75 * seed.depth);
  return { x, y, radius };
}
function nodeBrightness(seed, phase, rms, spectrum, reaction) {
  const base = 0.55 + 0.45 * seed.glowRoll;
  const slow = 0.88 + 0.12 * Math.sin(TAU2 * (2 * phase + seed.twinklePhase));
  const breath = 1 + reaction * 0.9 * clamp01(rms);
  const sparkle = clamp01(spectrum[seed.twinkleBin] ?? 0);
  const smallness = 1 - 0.65 * seed.sizeRoll;
  const twinkle = 1 + reaction * 2.2 * smallness * sparkle * sparkle;
  return base * slow * breath * twinkle;
}
function clamp01(value) {
  return Math.min(1, Math.max(0, value));
}
function lastIndexAtOrBefore(onsets, time, inclusive) {
  let lo = 0;
  let hi = onsets.length;
  while (lo < hi) {
    const mid = lo + hi >> 1;
    const value = onsets[mid]?.time ?? Infinity;
    if (inclusive ? value <= time : value < time)
      lo = mid + 1;
    else
      hi = mid;
  }
  return lo - 1;
}
function onsetBirths(onsets, nowSec, lifeSec, span, max) {
  const births = [];
  const notBefore = span ? span.start : -Infinity;
  for (let i = lastIndexAtOrBefore(onsets, nowSec, true);i >= 0 && births.length < max; i--) {
    const onset = onsets[i];
    if (!onset || onset.time < notBefore)
      break;
    const age = nowSec - onset.time;
    if (age > lifeSec)
      break;
    births.push({ id: i, age, life: lifeSec, strength: onset.strength });
  }
  const length = span ? span.end - span.start : 0;
  if (span && length > 0) {
    for (let i = lastIndexAtOrBefore(onsets, span.end, false);i >= 0 && births.length < max; i--) {
      const onset = onsets[i];
      if (!onset || onset.time < span.start)
        break;
      const age = nowSec - onset.time + length;
      if (age > lifeSec)
        break;
      if (onset.time <= nowSec)
        continue;
      births.push({ id: i, age, life: lifeSec, strength: onset.strength });
    }
  }
  return births;
}
function beatBirths(beat, bpm, lifeSec, beatsPerBar, max) {
  const secPerBeat = 60 / Math.max(1, bpm);
  const births = [];
  for (let k = Math.floor(beat);births.length < max; k--) {
    const age = (beat - k) * secPerBeat;
    if (age > lifeSec)
      break;
    const strong = (k % beatsPerBar + beatsPerBar) % beatsPerBar === 0;
    const id = (k % ID_PERIOD_BEATS + ID_PERIOD_BEATS) % ID_PERIOD_BEATS;
    births.push({ id: 1000 + id, age, life: lifeSec, strength: strong ? 1 : 0.65 });
  }
  return births;
}
function baselineBirths(beat, bpm, slots) {
  const secPerBeat = 60 / Math.max(1, bpm);
  const births = [];
  for (let s = 0;s < slots; s++) {
    const period = SLOT_PERIODS[s % SLOT_PERIODS.length] ?? 4;
    const shifted = beat + hash01(s, 40) * period;
    const cycle = Math.floor(shifted / period);
    const local = shifted / period - cycle;
    const cycles = ID_PERIOD_BEATS / period;
    const id = 4000 + s * 64 + (cycle % cycles + cycles) % cycles;
    births.push({ id, age: local * period * secPerBeat, life: period * secPerBeat * 0.9, strength: 0.7 });
  }
  return births;
}
function boxEnvelope(age, life, strength) {
  const rise = smooth(0, 0.07, age);
  const fall = 1 - smooth(life * 0.5, life, age);
  return {
    alpha: rise * fall,
    flash: strength * Math.exp(-age * 7) * rise,
    lock: 1 + 0.9 * Math.exp(-age * 13)
  };
}
function placeBoxes(births, seeds, states, limit) {
  const boxable = [];
  for (const seed of seeds)
    if (seed.boxable)
      boxable.push(seed.index);
  const pool = boxable.length > 0 ? boxable : seeds.map((seed) => seed.index);
  const boxes = [];
  if (pool.length === 0)
    return boxes;
  for (const birth of births) {
    if (boxes.length >= limit)
      break;
    const nodeIndex = pool[Math.floor(hash01(birth.id, 31) * pool.length)] ?? 0;
    const seed = seeds[nodeIndex];
    const state = states[nodeIndex];
    if (!seed || !state)
      continue;
    const env = boxEnvelope(birth.age, birth.life, birth.strength);
    if (env.alpha <= 0.002)
      continue;
    const half = (0.026 + 3 * state.radius) * env.lock;
    boxes.push({
      node: nodeIndex,
      x: state.x,
      y: state.y,
      halfW: half * seed.boxW,
      halfH: half * seed.boxH,
      alpha: env.alpha * (0.55 + 0.45 * birth.strength),
      flash: env.flash,
      ticks: seed.ticks ? 1 : 0
    });
  }
  return boxes;
}
function edgeReach(halfW, halfH, dx, dy) {
  const tx = Math.abs(dx) > 0.000001 ? halfW / Math.abs(dx) : Infinity;
  const ty = Math.abs(dy) > 0.000001 ? halfH / Math.abs(dy) : Infinity;
  return Math.min(tx, ty);
}
function linkBoxes(boxes, maxDist, max) {
  const candidates = [];
  for (let i = 0;i < boxes.length; i++) {
    const a = boxes[i];
    if (!a)
      continue;
    for (let j = i + 1;j < boxes.length; j++) {
      const b = boxes[j];
      if (!b || a.node === b.node)
        continue;
      const dx = b.x - a.x;
      const dy = b.y - a.y;
      const dist = Math.hypot(dx, dy);
      if (dist >= maxDist || dist < 0.0001)
        continue;
      const nx = dx / dist;
      const ny = dy / dist;
      const startReach = edgeReach(a.halfW, a.halfH, nx, ny);
      const endReach = edgeReach(b.halfW, b.halfH, nx, ny);
      if (startReach + endReach >= dist)
        continue;
      const alpha = Math.min(a.alpha, b.alpha) * (1 - smooth(maxDist * 0.5, maxDist, dist));
      if (alpha <= 0.002)
        continue;
      candidates.push({
        ax: a.x + nx * startReach,
        ay: a.y + ny * startReach,
        bx: b.x - nx * endReach,
        by: b.y - ny * endReach,
        alpha,
        dist
      });
    }
  }
  candidates.sort((p, q) => p.dist - q.dist);
  return candidates.slice(0, max).map(({ ax, ay, bx, by, alpha }) => ({ ax, ay, bx, by, alpha }));
}

// ../../../packages/modules-builtin/src/hero/sky/nodes.ts
var BEATS_PER_BAR = 4;
var LINK_MAX_DIST = 0.34;
var BASELINE_SHARE = 0.4;
var FRAGMENT = `
${SKY_GLSL}
#define NODES ${MAX_NODES}
#define BOXES ${MAX_BOXES}
#define LINKS ${MAX_LINKS}
// x, y, радиус, яркость (в высотах зоны)
uniform vec4 uNode[NODES];
// x, y, полуширина, полувысота
uniform vec4 uBoxA[BOXES];
// прозрачность, вспышка, метки координат
uniform vec4 uBoxB[BOXES];
// начало и конец связи
uniform vec4 uLinkA[LINKS];
uniform float uLinkAlpha[LINKS];
uniform float uDepth;
uniform float uFog;
uniform float uTheta;
uniform float uBreath;
uniform float uHigh;
uniform float uHit;
// Пиксель в высотах зоны и половина толщины линии.
uniform float uPx;
uniform float uHw;

float segDist(vec2 p, vec2 a, vec2 b) {
  vec2 pa = p - a;
  vec2 ba = b - a;
  float h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-8), 0.0, 1.0);
  return length(pa - ba * h);
}

// Покрытие линии: резкий край шириной в один пиксель, не уже uHw.
float coverage(float d) {
  return clamp((uHw - d) / uPx + 0.5, 0.0, 1.0);
}

// Один слой пылинок: по одной на ячейку, дрейф по кругу замыкается с петлёй.
float dustLayer(vec2 p, float scale, float seed, float radius) {
  vec2 g = p * scale + vec2(cos(uTheta), sin(uTheta)) * 0.35;
  vec2 cell = floor(g);
  vec2 f = fract(g) - 0.5;
  vec2 h = hash22(cell + seed);
  float present = step(0.58, hash12(cell + seed + 7.3));
  float d = length(f - (h - 0.5) * 0.6) / scale;
  float r = max(radius, uPx * 0.9);
  float twinkle = 0.5 + 0.5 * sin(2.0 * uTheta + h.x * TAU);
  float lift = 1.0 + uHigh * 2.2 * h.y;
  return present * exp(-(d * d) / (r * r)) * (0.35 + 0.65 * twinkle) * lift;
}

void main() {
  vec2 p = heroCoord();
  vec2 loop = vec2(cos(uTheta), sin(uTheta));

  vec3 sky = skyGradient(p.y, uDepth);
  vec2 u = vec2(p.x * 1.1, p.y * 1.5) * 1.5 + loop * 0.45;
  float f = fbm(u, 0.0, 4);
  float mist = smoothstep(-0.18, 0.5, f);
  float low = smoothstep(0.15, -0.55, p.y);
  vec3 haze = mix(skyHorizon(uDepth), vec3(1.0), 0.55);
  sky = mix(sky, haze, uFog * (0.5 * mist + 0.35 * low));
  sky *= 1.0 - uFog * 0.05 * (1.0 - mist);
  sky = mix(sky, vec3(1.0), uBreath * 0.035);

  float luma = dot(sky, vec3(0.299, 0.587, 0.114));
  // 1 на бледном небе (линии темнее), 0 на глубоком (линии белые).
  float k = smoothstep(0.35, 0.65, luma);
  vec3 lightGlow = mix(uGlow, vec3(1.0), 0.35);
  vec3 deepGlow = mix(uAccent * uAccent, uGlow, 0.35);
  vec3 haloCol = mix(lightGlow, deepGlow, k);
  vec3 lineCol = mix(vec3(1.0), mix(uAccent * uAccent, uInk, 0.12) * 0.8, k);

  float core = 0.0;
  float halo = 0.0;
  for (int i = 0; i < NODES; i++) {
    vec4 n = uNode[i];
    if (n.w <= 0.0) continue;
    vec2 d = p - n.xy;
    float d2 = dot(d, d);
    float r = max(n.z, uPx);
    float reach = r * 9.0;
    if (d2 > reach * reach) continue;
    core += n.w * exp(-d2 / (r * r * 0.9));
    halo += n.w * 0.5 * exp(-d2 / (r * r * 14.0));
  }

  float dust = dustLayer(p, 15.0, 0.0, 0.0016) + dustLayer(p, 26.0, 11.0, 0.001);

  float boxCov = 0.0;
  float fill = 0.0;
  for (int i = 0; i < BOXES; i++) {
    vec4 a = uBoxA[i];
    vec4 b = uBoxB[i];
    if (b.x <= 0.0) continue;
    vec2 d = p - a.xy;
    vec2 q = abs(d) - a.zw;
    float sd = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0);
    if (sd > 0.04) continue;
    float line = coverage(abs(sd));
    if (b.z > 0.5) {
      vec2 tl = a.xy + vec2(-a.z, a.w);
      vec2 br = a.xy + vec2(a.z, -a.w);
      float tick = min(
        min(segDist(p, tl, tl + vec2(-0.018, 0.0)), segDist(p, tl, tl + vec2(0.0, 0.018))),
        min(segDist(p, br, br + vec2(0.0, -0.018)), segDist(p, br, br + vec2(0.018, 0.0))));
      line = max(line, coverage(tick));
    }
    boxCov = max(boxCov, line * b.x * (1.0 + 0.5 * b.y));
    fill = max(fill, step(sd, 0.0) * b.y * b.x * 0.16);
  }

  float linkCov = 0.0;
  for (int i = 0; i < LINKS; i++) {
    float alpha = uLinkAlpha[i];
    if (alpha <= 0.0) continue;
    vec4 l = uLinkA[i];
    vec2 lo = min(l.xy, l.zw) - 0.01;
    vec2 hi = max(l.xy, l.zw) + 0.01;
    if (any(lessThan(p, lo)) || any(greaterThan(p, hi))) continue;
    linkCov = max(linkCov, coverage(segDist(p, l.xy, l.zw)) * alpha);
  }

  vec3 col = sky;
  col = mix(col, haloCol, clamp(halo, 0.0, 1.0) * 0.55);
  col += lightGlow * clamp(halo, 0.0, 1.0) * 0.22 * (1.0 - k);
  col = mix(col, haloCol, clamp(fill, 0.0, 1.0));
  col = mix(col, mix(vec3(1.0), lightGlow, 0.3), clamp(dust, 0.0, 1.0) * 0.85);
  col = mix(col, vec3(1.0), clamp(core, 0.0, 1.0));

  float lineCov = max(boxCov, linkCov * 0.8);
  float lineAlpha = mix(0.8, 0.6, k) + uHit * 0.2;
  col = mix(col, lineCol, clamp(lineCov * lineAlpha, 0.0, 1.0));

  gl_FragColor = vec4(col, 1.0);
}
`;
var params2 = {
  depth: { kind: "slider", label: "ГЛУБИНА НЕБА", min: 0, max: 1, step: 0.01, default: 0.5 },
  count: { kind: "slider", label: "ЧИСЛО УЗЛОВ", min: 10, max: MAX_NODES, step: 1, default: 34 },
  boxes: { kind: "slider", label: "РАМКИ И СВЯЗИ", min: 0, max: MAX_BOXES, step: 1, default: 10 },
  fog: { kind: "slider", label: "ПЛОТНОСТЬ ДЫМКИ", min: 0, max: 1, step: 0.01, default: 0.5 },
  reaction: { kind: "slider", label: "РЕАКЦИЯ НА МУЗЫКУ", min: 0, max: 1, step: 0.01, default: 0.7 },
  loopBars: { kind: "slider", label: "ПЕТЛЯ ДВИЖЕНИЯ, ТАКТОВ", min: 1, max: 8, step: 1, default: 4 }
};
function scheduleBirths(frame, sensitivity, max, cache) {
  if (max <= 0)
    return [];
  const sourceT = frame.beat * 60 / Math.max(1, frame.bpm);
  const duration = estimateDuration(sourceT, frame.wave.progress);
  if (duration !== null) {
    const { peaks } = frame.wave;
    if (cache.peaks !== peaks || cache.duration !== duration || cache.sensitivity !== sensitivity) {
      cache.peaks = peaks;
      cache.duration = duration;
      cache.sensitivity = sensitivity;
      cache.onsets = extractOnsets(peaks, duration, sensitivity);
    }
    if (cache.onsets.length > 0) {
      const start = sourceT - frame.loopT;
      const { fragment } = frame.wave;
      const length = (fragment.end - fragment.start) * duration;
      const span = length > 0 ? { start, end: start + length } : null;
      return onsetBirths(cache.onsets, sourceT, BOX_LIFE_SEC, span, max);
    }
  }
  return beatBirths(frame.beat, frame.bpm, BOX_LIFE_SEC, BEATS_PER_BAR, max);
}
var heroSkyNodes = defineHero({
  meta: { id: "builtin.hero.sky-nodes", name: "TRACKING NODES", params: params2 },
  fragment: FRAGMENT,
  setup() {
    let seeds = [];
    let seedCount = -1;
    const cache = { peaks: null, duration: 0, sensitivity: -1, onsets: [] };
    const uniforms = {
      uNode: { value: Array.from({ length: MAX_NODES }, () => new Vector4) },
      uBoxA: { value: Array.from({ length: MAX_BOXES }, () => new Vector4) },
      uBoxB: { value: Array.from({ length: MAX_BOXES }, () => new Vector4) },
      uLinkA: { value: Array.from({ length: MAX_LINKS }, () => new Vector4) },
      uLinkAlpha: { value: new Float32Array(MAX_LINKS) },
      uDepth: floatUniform(0.35),
      uFog: floatUniform(0.5),
      uTheta: floatUniform(),
      uBreath: floatUniform(),
      uHigh: floatUniform(),
      uHit: floatUniform(),
      uPx: floatUniform(0.001),
      uHw: floatUniform(0.0006)
    };
    return {
      uniforms,
      update: (frame, values, view) => {
        const u = uniforms;
        const count = Math.round(clamp(values.count, 1, MAX_NODES));
        if (count !== seedCount) {
          seedCount = count;
          seeds = nodeSeeds(count);
        }
        const reaction = clamp(values.reaction, 0, 1);
        const phase = loopPhase(frame.bar, values.loopBars);
        const { rms, bands, spectrum, onset } = frame.audio;
        const highs = clamp(((bands[4] ?? 0) + (bands[5] ?? 0) + (bands[6] ?? 0)) / 3, 0, 1);
        const states = seeds.map((seed) => nodeState(seed, phase, { aspect: view.aspect, drift: 0.8 }));
        for (let i = 0;i < MAX_NODES; i++) {
          const target = u.uNode.value[i];
          const seed = seeds[i];
          const state = states[i];
          if (!target)
            continue;
          if (!seed || !state)
            target.set(0, 0, 1, 0);
          else
            target.set(state.x, state.y, state.radius, nodeBrightness(seed, phase, rms, spectrum, reaction));
        }
        const total = Math.round(clamp(values.boxes, 0, MAX_BOXES));
        const baseline = Math.round(total * BASELINE_SHARE);
        const births = [
          ...scheduleBirths(frame, 0.35 + 0.5 * reaction, total - baseline, cache),
          ...baselineBirths(frame.beat, frame.bpm, baseline)
        ];
        const boxes = placeBoxes(births, seeds, states, total);
        const links = linkBoxes(boxes, LINK_MAX_DIST, MAX_LINKS);
        for (let i = 0;i < MAX_BOXES; i++) {
          const a = u.uBoxA.value[i];
          const b = u.uBoxB.value[i];
          const box = boxes[i];
          if (!a || !b)
            continue;
          if (!box)
            b.set(0, 0, 0, 0);
          else {
            a.set(box.x, box.y, box.halfW, box.halfH);
            b.set(box.alpha, box.flash * reaction, box.ticks, 0);
          }
        }
        for (let i = 0;i < MAX_LINKS; i++) {
          const a = u.uLinkA.value[i];
          const link = links[i];
          if (!a)
            continue;
          if (!link)
            u.uLinkAlpha.value[i] = 0;
          else {
            a.set(link.ax, link.ay, link.bx, link.by);
            u.uLinkAlpha.value[i] = link.alpha;
          }
        }
        const px = 1 / Math.max(1, view.h);
        u.uDepth.value = values.depth;
        u.uFog.value = values.fog;
        u.uTheta.value = phase * Math.PI * 2;
        u.uBreath.value = reaction * clamp(rms, 0, 1);
        u.uHigh.value = reaction * highs;
        u.uHit.value = reaction * clamp(onset, 0, 1);
        u.uPx.value = px;
        u.uHw.value = Math.max(0.0006, 0.5 * px);
      }
    };
  }
});

// .gen/sky-nodes.ts
var sky_nodes_default = heroSkyNodes;
export {
  sky_nodes_default as default
};
