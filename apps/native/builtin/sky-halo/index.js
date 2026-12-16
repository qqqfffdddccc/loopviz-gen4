// Собрано build.ts из packages/modules-builtin/src/hero/sky/halo.ts. Не править вручную.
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
function lastIndexBefore(onsets, time, inclusive) {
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
function activeRings(onsets, nowSec, lifeSec, span, max) {
  const rings = [];
  const notBefore = span ? span.start : -Infinity;
  for (let i = lastIndexBefore(onsets, nowSec, true);i >= 0 && rings.length < max; i--) {
    const onset = onsets[i];
    if (!onset || onset.time < notBefore)
      break;
    const age = nowSec - onset.time;
    if (age > lifeSec)
      break;
    rings.push({ age, strength: onset.strength });
  }
  const length = span ? span.end - span.start : 0;
  if (span && length > 0) {
    for (let i = lastIndexBefore(onsets, span.end, false);i >= 0 && rings.length < max; i--) {
      const onset = onsets[i];
      if (!onset || onset.time < span.start)
        break;
      const age = nowSec - onset.time + length;
      if (age > lifeSec)
        break;
      if (onset.time <= nowSec)
        continue;
      rings.push({ age, strength: onset.strength });
    }
  }
  return rings;
}
function beatRings(beat, bpm, lifeSec, beatsPerBar, max) {
  const secPerBeat = 60 / Math.max(1, bpm);
  const newest = Math.floor(beat);
  const rings = [];
  for (let k = newest;rings.length < max; k--) {
    const age = (beat - k) * secPerBeat;
    if (age > lifeSec)
      break;
    const strong = (k % beatsPerBar + beatsPerBar) % beatsPerBar === 0;
    rings.push({ age, strength: strong ? 1 : 0.6 });
  }
  return rings;
}

// ../../../packages/modules-builtin/src/hero/sky/halo-pulse.ts
var BEATS_PER_BAR = 4;
var BEAT_WEIGHT = 0.5;
var BEAT_DECAY = 6;
var FIRST_BEAT_GAIN = 1;
var OTHER_BEAT_GAIN = 0.6;
var clamp01 = (x) => Math.min(1, Math.max(0, Number.isFinite(x) ? x : 0));
function beatPulse(beat, beatsPerBar = BEATS_PER_BAR, decay = BEAT_DECAY) {
  if (!Number.isFinite(beat))
    return 0;
  const index = Math.floor(beat);
  const phase = beat - index;
  const slot = (index % beatsPerBar + beatsPerBar) % beatsPerBar;
  const gain = slot === 0 ? FIRST_BEAT_GAIN : OTHER_BEAT_GAIN;
  return gain * Math.exp(-phase * decay);
}
function haloPulse(onset, beat) {
  const hit = clamp01(onset);
  return Math.min(1, Math.max(hit, beatPulse(beat) * BEAT_WEIGHT));
}
function highBandLevel(bands, count = 3) {
  const n = bands.length;
  if (n === 0)
    return 0;
  const take = Math.min(count, n);
  let sum = 0;
  for (let i = n - take;i < n; i++)
    sum += bands[i] ?? 0;
  return clamp01(sum / take);
}
function lowBandLevel(bands, count = 2) {
  const n = bands.length;
  if (n === 0)
    return 0;
  const take = Math.min(count, n);
  let sum = 0;
  for (let i = 0;i < take; i++)
    sum += bands[i] ?? 0;
  return clamp01(sum / take);
}
var LOW_BOOST = 1.15;
var LEVEL_BOOST = 1.4;
var HIGH_BOOST = 1.8;
var RING_EXPAND = 0.06;
var BLOOM_LEVEL = 0.5;
var BLOOM_KICK = 0.9;
var CORE_LEVEL = 0.6;
var CORE_KICK = 0.45;
function haloDrive(audio, beat, react) {
  const k = clamp01(react);
  const level = clamp01(audio.rms * LEVEL_BOOST);
  const pulse = haloPulse(audio.onset, beat);
  const kick = clamp01(Math.max(lowBandLevel(audio.bands) * LOW_BOOST, pulse));
  const sparkle = clamp01(highBandLevel(audio.bands) * HIGH_BOOST);
  return {
    level,
    kick,
    sparkle: sparkle * k,
    ringScale: 1 + RING_EXPAND * k * kick,
    bloom: 1 + k * (BLOOM_LEVEL * level + BLOOM_KICK * kick),
    coreScale: 1 + k * (CORE_LEVEL * level + CORE_KICK * kick)
  };
}
var SHOCKWAVE_LIFE_SEC = 0.6;
var SHOCKWAVE_MAX = 4;
var SHOCKWAVE_SENSITIVITY = 0.6;
var SHOCKWAVE_R0 = 0.3;
var SHOCKWAVE_R1 = 2.4;
var SHOCKWAVE_FADE_IN = 0.08;
var DEAD_SHOCKWAVE = { radius: 0, width: 0, alpha: 0 };
function shockwaveState(age, strength, life = SHOCKWAVE_LIFE_SEC) {
  const t = age / life;
  if (!(t >= 0 && t < 1) || !(strength > 0))
    return DEAD_SHOCKWAVE;
  const ease = 1 - (1 - t) ** 3;
  const fadeIn = Math.min(1, t / SHOCKWAVE_FADE_IN);
  return {
    radius: SHOCKWAVE_R0 + (SHOCKWAVE_R1 - SHOCKWAVE_R0) * ease,
    width: 0.035 + 0.07 * t,
    alpha: Math.min(1, strength) * (1 - t) ** 1.6 * fadeIn * fadeIn * (3 - 2 * fadeIn)
  };
}
function fillShockwaves(rings, haloRadius, gain, out, life = SHOCKWAVE_LIFE_SEC) {
  const slots = Math.min(out.radius.length, out.width.length, out.alpha.length);
  for (let i = 0;i < slots; i++) {
    const ring = rings[i];
    const state = ring ? shockwaveState(ring.age, ring.strength * gain, life) : DEAD_SHOCKWAVE;
    out.radius[i] = state.radius * haloRadius;
    out.width[i] = state.width * haloRadius;
    out.alpha[i] = state.alpha;
  }
}
function createShockwaveCache() {
  return { peaks: null, duration: 0, onsets: [] };
}
function scheduleShockwaves(frame, cache, life = SHOCKWAVE_LIFE_SEC, max = SHOCKWAVE_MAX) {
  const sourceT = frame.beat * 60 / Math.max(1, frame.bpm);
  const duration = estimateDuration(sourceT, frame.wave.progress);
  if (duration !== null) {
    const { peaks, fragment } = frame.wave;
    if (cache.peaks !== peaks || cache.duration !== duration) {
      cache.peaks = peaks;
      cache.duration = duration;
      cache.onsets = extractOnsets(peaks, duration, SHOCKWAVE_SENSITIVITY);
    }
    if (cache.onsets.length > 0) {
      const start = sourceT - frame.loopT;
      const length = (fragment.end - fragment.start) * duration;
      const span = length > 0 ? { start, end: start + length } : null;
      return activeRings(cache.onsets, sourceT, life, span, max);
    }
  }
  return beatRings(frame.beat, frame.bpm, life, BEATS_PER_BAR, max);
}

// ../../../packages/modules-builtin/src/hero/sky/halo.ts
var LOOP_BARS = 4;
var MOTES = 20;
var BASE_CORE_R = 0.035;
var BASE_HALO_R = 0.3;
var FRAGMENT = `
${SKY_GLSL}
#define MOTES ${MOTES}
#define SW ${SHOCKWAVE_MAX}
uniform float uTheta;
uniform float uDepth;
uniform float uSunY;
uniform float uHaloR;
uniform float uHaloI;
uniform float uDogsI;
uniform float uPillar;
uniform float uHaze;
uniform float uGlowK;
uniform float uCoreR;
uniform float uFlick;
uniform float uSoft;
uniform float uBloom;
uniform float uWobble;
uniform float uKick;
uniform float uSwR[SW];
uniform float uSwW[SW];
uniform float uSwA[SW];

vec3 spectrum(float t) {
  return 0.5 + 0.5 * cos(TAU * (t + vec3(0.0, 0.33, 0.67)));
}

// Мягкий внутренний край и спад наружу: профиль кольца 22 градуса.
float ringProfile(float r, float radius, float wIn, float wOut) {
  float d = r - radius;
  return smoothstep(-wIn, 0.0, d) * exp(-max(d, 0.0) / wOut);
}

// Веер лучей: две сетки спиц вращаются навстречу друг другу, полный оборот сетки кратен периоду петли.
// Три отсчёта по углу дают дешёвое радиальное размытие, ширина спиц растёт с мягкостью.
float rayFan(float a, float soft) {
  float e1 = mix(110.0, 34.0, soft);
  float e2 = mix(200.0, 64.0, soft);
  float da = 0.004 + 0.022 * soft;
  float sum = 0.0;
  for (int i = -1; i <= 1; i++) {
    float b = a + float(i) * da;
    float w = i == 0 ? 0.5 : 0.25;
    sum += w * (pow(abs(cos(b * 3.0 + 0.4 - uTheta)), e1) + 0.6 * pow(abs(cos(b * 5.0 + 1.1 + uTheta)), e2));
  }
  return sum;
}

// Пылинки и боке: мягкие диски поднимаются вверх, число кругов за петлю целое, мерцание кратно периоду.
float moteField(vec2 p, vec2 sun) {
  float acc = 0.0;
  float ph = uTheta / TAU;
  float near = 0.55 + 0.9 * exp(-length(p - sun) * 1.6);
  for (int i = 0; i < MOTES; i++) {
    float fi = float(i);
    vec2 h = hash22(vec2(fi * 1.713 + 3.1, 7.7));
    vec2 g = hash22(vec2(fi * 2.371 + 11.3, 1.9));
    float lap = 1.0 + floor(g.x * 2.0);
    float rise = fract(h.y + ph * lap);
    float sway = 1.0 + floor(g.y * 3.0);
    vec2 c = vec2((h.x - 0.5) * (uAspect + 0.2) + 0.03 * sin(uTheta * sway + h.x * TAU), mix(-0.58, 0.58, rise));
    float rad = mix(0.005, 0.02, g.y * g.y) * (1.0 + 0.5 * uSoft) * (1.0 + 0.6 * uFlick * g.x);
    vec2 d = p - c;
    float d2 = dot(d, d);
    if (d2 > 6.0 * rad * rad) continue;
    float dist = sqrt(d2);
    float rimD = (dist - rad * 0.8) / (rad * 0.3);
    float disc = smoothstep(rad * 1.15, rad * 0.4, dist) + 0.35 * exp(-rimD * rimD);
    float fade = smoothstep(0.0, 0.14, rise) * (1.0 - smoothstep(0.78, 1.0, rise));
    float tw = pow(0.5 + 0.5 * sin(uTheta * (2.0 + floor(h.x * 3.0)) + g.x * TAU), 2.0);
    acc += disc * fade * (0.25 + 0.75 * tw) * (0.5 + 0.9 * uFlick * tw) * near * (0.4 + 0.6 * g.y);
  }
  return acc;
}

// Искорки света в столбе: ячейки едут вниз на целое число рядов за петлю, мигают с целой частотой.
float pillarSparkles(vec2 q, float pw) {
  float ph = uTheta / TAU;
  vec2 g = vec2(q.x * 150.0, -q.y * 26.0 - ph * 8.0);
  vec2 id = floor(g);
  vec2 f = fract(g) - 0.5;
  float h = hash12(id);
  if (h < 0.78) return 0.0;
  vec2 off = (hash22(id + 13.0) - 0.5) * 0.5;
  vec2 e = f - off;
  float shape = exp(-dot(e, e) * 36.0);
  float k = 1.0 + floor((h - 0.78) / 0.22 * 2.99);
  float tw = pow(0.5 + 0.5 * sin(uTheta * k + h * 91.0), 4.0);
  float below = max(-q.y, 0.0);
  float column = exp(-(q.x * q.x) / (pw * pw * 1.6));
  return shape * tw * column * smoothstep(-0.04, 0.02, -q.y) * exp(-below / 0.38);
}

void main() {
  vec2 p = heroCoord();
  vec2 loop = vec2(cos(uTheta), sin(uTheta));
  float ph = uTheta / TAU;
  float soft = uSoft;
  // Лёгкое дыхание положения солнца: гармоники петли, поэтому стык бесшовный.
  vec2 sun = vec2(0.012 * sin(uTheta), uSunY + 0.005 * sin(2.0 * uTheta + 1.0));
  vec2 q = p - sun;
  float r = length(q);
  float a = atan(q.y, q.x + 1e-5);

  vec3 sky = skyGradient(p.y, uDepth);
  vec3 tint = mix(vec3(1.0), uGlow, 0.18);
  vec3 cool = mix(tint, uAccent * 1.25, 0.3);

  float wideGlow = exp(-r * 2.6);
  float midGlow = exp(-r * r / 0.05);
  sky = mix(sky, mix(skyHorizon(uDepth), vec3(1.0), 0.5), wideGlow * 0.3);

  // Кольцо чуть дышит: низкочастотный шум по углу, движется по кругу в пространстве шума.
  float wob = gnoise(vec2(cos(a), sin(a)) * 2.2 + loop * 0.9 + vec2(4.0, 1.0), 0.0);
  float haloR = uHaloR * (1.0 + uWobble * wob);

  // Небо внутри кольца чуть темнее, как на фотографиях гало.
  float inside = smoothstep(haloR, haloR * 0.3, r);
  sky *= 1.0 - uHaloI * 0.03 * inside * (1.0 - midGlow);

  vec3 light = vec3(0.0);

  // Солнце: яркое ядро и два слоя ореола.
  float core = exp(-(r * r) / (uCoreR * uCoreR));
  float disc = 1.0 - smoothstep(uCoreR * 0.55, uCoreR * mix(0.95, 1.5, soft), r);
  light += tint * (core * 2.4 + disc * 3.0) * uGlowK;
  light += tint * midGlow * 0.5 * uGlowK;
  light += tint * wideGlow * 0.22 * uGlowK;

  // Широкое мягкое свечение: три слоя радиусов, набухает на кике.
  float bloomK = soft * uBloom * 1.4;
  float bloom = exp(-r * r / 0.012) * 0.45 + exp(-r * r / 0.09) * 0.3 + exp(-r * r / 0.5) * 0.16;
  light += tint * bloom * bloomK;

  // Гало 22 градуса с дисперсией: красный край внутри, синий снаружи. Края размыты слайдером СВЕЧЕНИЕ.
  float azimuth = 0.8 + 0.2 * sin(a * 3.0 + 1.3) + 0.35 * pow(abs(cos(a)), 8.0);
  float wIn = mix(0.007, 0.024, soft);
  float wOut = haloR * mix(0.17, 0.26, soft);
  vec3 ring = vec3(
    ringProfile(r, haloR * 0.986, wIn, wOut),
    ringProfile(r, haloR, wIn, wOut),
    ringProfile(r, haloR * 1.014, wIn, wOut)
  );
  vec3 ringCol = mix(vec3(ring.g), ring, 0.4) * tint;
  light += ringCol * azimuth * uHaloI * 0.55;

  // Ударные волны от онсетов: расширяющиеся кольца с лёгкой дисперсией.
  for (int i = 0; i < SW; i++) {
    float al = uSwA[i];
    if (al <= 0.0) continue;
    float w = uSwW[i] * (1.0 + 1.2 * soft);
    float d = (r - uSwR[i]) / w;
    vec3 sw = vec3(exp(-(d + 0.3) * (d + 0.3)), exp(-d * d), exp(-(d - 0.3) * (d - 0.3)));
    float fill = exp(-max(-d, 0.0) * 0.5) * step(d, 0.0) * 0.08;
    light += tint * (mix(vec3(sw.g), sw, 0.35) + fill) * al * 0.8 * (0.85 + 0.15 * sin(a * 2.0 + 0.7));
  }

  // Верхняя касательная дуга: касается гало сверху и уходит в стороны.
  float arcR = haloR * 1.6;
  vec2 arcC = vec2(0.0, haloR + arcR);
  float arcSigned = length(q - arcC) - arcR;
  float arcMask = smoothstep(haloR * 1.45, haloR * 0.25, abs(q.x)) * smoothstep(arcC.y + 0.01, arcC.y - 0.03, q.y);
  float arc = exp(-(arcSigned * arcSigned) / (0.00009 * (1.0 + 4.0 * soft))) * arcMask;
  vec3 arcCol = mix(vec3(1.0), spectrum(clamp(0.5 + arcSigned * 28.0, 0.0, 0.7)), 0.3);
  light += arcCol * tint * arc * uHaloI * 0.16 * (1.0 + 0.4 * soft);

  // Паргелии на высоте солнца с хвостом наружу. Покачиваются по гармоникам петли, левый и правый в противофазе.
  float side = abs(q.x);
  float sgn = q.x >= 0.0 ? 1.0 : -1.0;
  float dogX = uHaloR * (1.03 + 0.015 * sin(2.0 * uTheta));
  vec2 dd = vec2(side - dogX, q.y - 0.006 * sgn * sin(uTheta));
  vec2 ds = dd * vec2(1.0, 1.7);
  float spot = exp(-dot(ds, ds) / (0.00022 * (1.0 + 1.6 * soft)));
  float outer = max(side - dogX, 0.0);
  float tail = exp(-abs(q.y) / (0.0055 * (1.0 + 1.5 * soft))) * exp(-outer / 0.17) * smoothstep(dogX * 0.9, dogX * 1.02, side);
  vec3 dogCol = mix(vec3(1.0, 0.8, 0.7), vec3(0.72, 0.86, 1.0), smoothstep(0.0, 0.2, outer));
  light += dogCol * tint * (spot * 1.1 + tail * 0.4) * uDogsI;

  // Слабый паргелический круг по горизонту солнца.
  light += cool * exp(-abs(q.y) / 0.0035) * exp(-side * 1.5) * 0.04 * uHaloI;

  // Анаморфная горизонтальная полоса: тонкое ядро и широкий слабый шлейф, ширина дышит.
  float flareW = 0.004 + 0.007 * soft;
  float flareLen = 1.0 + 0.1 * sin(uTheta + 0.5);
  float flare = exp(-abs(q.y) / (flareW * (1.0 + 0.15 * sin(2.0 * uTheta)))) * exp(-side * 1.7 / flareLen) * 0.38
    + exp(-abs(q.y) / 0.03) * exp(-side * 2.6 / flareLen) * 0.1;
  light += cool * flare * soft * uBloom * (0.7 + 0.8 * uKick);

  // Призраки линзы на оси через центр кадра: сдвигаются вместе с солнцем.
  for (int i = 0; i < 4; i++) {
    float fi = float(i);
    float t = fi < 3.0 ? -0.7 - 0.9 * fi : 0.55;
    vec2 gp = sun * t;
    float gs = 0.022 + 0.011 * fi;
    float gd = length(p - gp);
    float rimD = (gd - gs) / (gs * (0.3 + 0.5 * soft));
    float rim = exp(-rimD * rimD);
    float body = exp(-(gd * gd) / (gs * gs * 0.8));
    vec3 gcol = mix(vec3(1.0), spectrum(0.08 + 0.22 * fi), 0.45) * tint;
    light += gcol * (rim * 0.6 + body * 0.4) * 0.045 * soft * (0.7 + 0.3 * sin(uTheta + fi * 1.7)) * (0.6 + 0.9 * uKick);
  }

  // Вертикальный столб света: вниз сильнее и шире, вверх короче. Края размыты, ширина дышит.
  float below = max(-q.y, 0.0);
  float above = max(q.y, 0.0);
  float pw = (0.014 + below * 0.11 + above * 0.03) * (1.0 + 0.6 * soft) * (1.0 + 0.06 * sin(2.0 * uTheta));
  float rawStreak = 0.62 + 0.38 * gnoise(vec2(q.x * 85.0, below * 1.7 + 3.0 - ph * 2.0), 2.0);
  float streak = mix(1.0, rawStreak, 1.0 - 0.45 * soft);
  float column = exp(-(q.x * q.x) / (pw * pw));
  float downBeam = column * smoothstep(0.0, 0.05, below) * exp(-below / 0.5) * streak;
  float upBeam = column * smoothstep(0.0, 0.03, above) * exp(-above / 0.2) * 0.45;
  light += cool * (downBeam * 2.6 + upBeam * 1.4) * uPillar * uGlowK;
  light += cool * pillarSparkles(q, pw) * (0.35 + 1.5 * uFlick) * uPillar * 1.6;

  // Лучи бликов: вращающийся и дышащий веер, на верхних полосах вспыхивает бусинами вдоль спиц.
  float breath = 1.0 + 0.18 * sin(2.0 * uTheta);
  float spikes = rayFan(a, soft);
  float flicker = 1.0 + uFlick * sin(a * 7.0 + uTheta * 3.0) * 0.8;
  float beads = pow(0.5 + 0.5 * sin(r * 70.0 - uTheta * 8.0 + a * 3.0), 3.0);
  float reach = 3.4 - 0.5 * sin(uTheta + 1.0);
  light += tint * spikes * flicker * (1.0 + 2.0 * uFlick * beads) * breath * exp(-r * reach) * 0.45 * (0.4 + 0.6 * uGlowK);

  // Тонкая дымка перистых облаков, скользит вбок на целый период шума за петлю.
  vec2 hp = vec2(p.y * 4.6 + 7.0 + loop.x * 0.25, p.x * 1.4 + 2.0 - ph * 2.0 + loop.y * 0.25);
  float n = fbm(hp, 2.0, 4);
  float wisps = smoothstep(0.02, 0.6, n);
  float lit = 0.45 + exp(-r * 2.2);
  light += tint * wisps * lit * uHaze * 0.2 * smoothstep(-0.5, 0.2, p.y);

  // Дрейфующая пыль и боке.
  light += tint * moteField(p, sun) * 0.2 * (0.45 + 0.55 * soft);

  vec3 col = 1.0 - (1.0 - sky) * exp(-light);
  col += (hash12(gl_FragCoord.xy) - 0.5) / 255.0;
  gl_FragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
}
`;
var params = {
  depth: { kind: "slider", label: "ГЛУБИНА НЕБА", min: 0, max: 1, step: 0.01, default: 0.8 },
  sunHeight: { kind: "slider", label: "ВЫСОТА СОЛНЦА", min: -0.2, max: 0.3, step: 0.01, default: 0.1 },
  halo: { kind: "slider", label: "СИЛА ГАЛО", min: 0, max: 1, step: 0.01, default: 0.7 },
  pillar: { kind: "slider", label: "СТОЛБ СВЕТА", min: 0, max: 1, step: 0.01, default: 0.6 },
  haze: { kind: "slider", label: "ПЕРИСТАЯ ДЫМКА", min: 0, max: 1, step: 0.01, default: 0.35 },
  glow: { kind: "slider", label: "СВЕЧЕНИЕ", min: 0, max: 1, step: 0.01, default: 0.6 },
  react: { kind: "slider", label: "РЕАКЦИЯ НА МУЗЫКУ", min: 0, max: 1, step: 0.01, default: 0.8 }
};
var skyHalo = defineHero({
  meta: { id: "builtin.hero.sky-halo", name: "HALO SUN", params },
  fragment: FRAGMENT,
  setup() {
    const shockCache = createShockwaveCache();
    const uniforms = {
      uTheta: floatUniform(),
      uDepth: floatUniform(0.35),
      uSunY: floatUniform(0.1),
      uHaloR: floatUniform(BASE_HALO_R),
      uHaloI: floatUniform(),
      uDogsI: floatUniform(),
      uPillar: floatUniform(),
      uHaze: floatUniform(),
      uGlowK: floatUniform(1),
      uCoreR: floatUniform(BASE_CORE_R),
      uFlick: floatUniform(),
      uSoft: floatUniform(0.6),
      uBloom: floatUniform(1),
      uWobble: floatUniform(),
      uKick: floatUniform(),
      uSwR: { value: new Float32Array(SHOCKWAVE_MAX) },
      uSwW: { value: new Float32Array(SHOCKWAVE_MAX) },
      uSwA: { value: new Float32Array(SHOCKWAVE_MAX) }
    };
    const shock = { radius: uniforms.uSwR.value, width: uniforms.uSwW.value, alpha: uniforms.uSwA.value };
    return {
      uniforms,
      update: (frame, values, view) => {
        const u = uniforms;
        const r = values.react;
        const drive = haloDrive(frame.audio, frame.beat, r);
        const { kick, level } = drive;
        const haloR = BASE_HALO_R * Math.min(1, view.aspect * 1.3) * drive.ringScale;
        u.uTheta.value = loopPhase(frame.bar, LOOP_BARS) * Math.PI * 2;
        u.uDepth.value = values.depth;
        u.uSunY.value = values.sunHeight;
        u.uHaloR.value = haloR;
        u.uHaloI.value = Math.min(1.5, values.halo * (0.6 + 0.9 * r * kick));
        u.uDogsI.value = Math.min(1.6, values.halo * (0.45 + 1.1 * r * kick));
        u.uPillar.value = values.pillar;
        u.uHaze.value = values.haze;
        u.uGlowK.value = 0.8 + r * (0.8 * level + 0.5 * kick);
        u.uCoreR.value = BASE_CORE_R * drive.coreScale;
        u.uFlick.value = drive.sparkle;
        u.uSoft.value = values.glow;
        u.uBloom.value = drive.bloom;
        u.uWobble.value = 0.012 * (0.4 + 0.6 * values.glow);
        u.uKick.value = kick * r;
        const births = scheduleShockwaves(frame, shockCache);
        fillShockwaves(births, haloR, 0.3 + 0.7 * r, shock);
      }
    };
  }
});

// .gen/sky-halo.ts
var sky_halo_default = skyHalo;
export {
  sky_halo_default as default
};
