// Собрано build.ts из packages/modules-builtin/src/hero/rings.ts. Не править вручную.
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

// ../../../packages/modules-builtin/src/hero/rings.ts
var RING_SOURCE_ONSETS = "Онсеты";
var RING_SOURCE_BEATS = "Доли такта";
var MAX_RINGS = 8;
var BEATS_PER_BAR = 4;
var FRAGMENT = `
#define RINGS ${MAX_RINGS}
uniform float uRingAge[RINGS];
uniform float uRingStr[RINGS];
uniform float uLife;
uniform float uMaxR;
uniform float uThick;
uniform float uSoften;
uniform float uDistort;
uniform float uCoreI;
uniform float uCoreR;
uniform float uTheta;

void main() {
  vec2 p = heroCoord();
  float r = length(p);
  vec2 dir = p / max(r, 1e-4);
  vec2 loop = vec2(cos(uTheta), sin(uTheta));

  float ink = 0.0;
  float hot = 0.0;
  for (int i = 0; i < RINGS; i++) {
    float str = uRingStr[i];
    float a = uRingAge[i] / uLife;
    if (str <= 0.0 || a < 0.0 || a >= 1.0) continue;

    float ease = 1.0 - pow(1.0 - a, 2.2);
    float wobble = gnoise(dir * 1.5 + vec2(float(i) * 7.13, a * 0.9) + loop * 0.2, 0.0);
    float radius = mix(0.035, uMaxR, ease) * (1.0 + uDistort * 0.09 * wobble * (0.25 + a));
    float width = uThick * (1.0 + uSoften * 5.0 * a);
    float d = (r - radius) / width;
    float profile = exp(-d * d);
    float birth = smoothstep(0.0, 0.025, a);
    float energy = str * pow(1.0 - a, 1.5) * birth * inversesqrt(1.0 + uSoften * 5.0 * a);

    ink = 1.0 - (1.0 - ink) * (1.0 - clamp(profile * energy * 0.85, 0.0, 1.0));
    float fresh = 1.0 - smoothstep(0.0, 0.4, a);
    hot = max(hot, profile * energy * fresh * 1.05);
  }

  float core = exp(-(r * r) / (uCoreR * uCoreR)) * uCoreI;
  float pip = 1.0 - smoothstep(0.004, 0.011, r);
  ink = max(ink, pip * 0.8);

  float accent = clamp(max(hot, core), 0.0, 1.4);
  vec3 col = mix(uInk, uAccent, smoothstep(0.08, 0.95, accent));
  col = mix(col, uGlow, smoothstep(0.85, 1.4, accent) * 0.7);
  float alpha = max(ink, smoothstep(0.02, 0.55, accent));
  gl_FragColor = vec4(col, clamp(alpha, 0.0, 1.0));
}
`;
var params2 = {
  source: { kind: "select", label: "РОЖДЕНИЕ КОЛЕЦ", options: [RING_SOURCE_ONSETS, RING_SOURCE_BEATS], default: RING_SOURCE_ONSETS },
  life: { kind: "slider", label: "ЖИЗНЬ КОЛЬЦА, С", min: 0.8, max: 5, step: 0.1, default: 2.6 },
  radius: { kind: "slider", label: "РАДИУС", min: 0.2, max: 1, step: 0.01, default: 0.55 },
  thickness: { kind: "slider", label: "ТОЛЩИНА", min: 0.004, max: 0.05, step: 0.001, default: 0.014 },
  softening: { kind: "slider", label: "РАЗМЫТИЕ С ВОЗРАСТОМ", min: 0, max: 1, step: 0.01, default: 0.55 },
  distort: { kind: "slider", label: "ИСКАЖЕНИЕ", min: 0, max: 1, step: 0.01, default: 0.5 },
  core: { kind: "slider", label: "ЯРКОСТЬ ЯДРА", min: 0, max: 1, step: 0.01, default: 0.8 },
  sensitivity: { kind: "slider", label: "ЧУВСТВИТЕЛЬНОСТЬ К УДАРАМ", min: 0, max: 1, step: 0.01, default: 0.5 }
};
function scheduleRings(frame, values, cache) {
  const sourceT = frame.beat * 60 / Math.max(1, frame.bpm);
  if (values.source === RING_SOURCE_ONSETS) {
    const duration = estimateDuration(sourceT, frame.wave.progress);
    if (duration !== null) {
      const { peaks } = frame.wave;
      if (cache.peaks !== peaks || cache.duration !== duration || cache.sensitivity !== values.sensitivity) {
        cache.peaks = peaks;
        cache.duration = duration;
        cache.sensitivity = values.sensitivity;
        cache.onsets = extractOnsets(peaks, duration, values.sensitivity);
      }
      if (cache.onsets.length > 0) {
        const start = sourceT - frame.loopT;
        const { fragment } = frame.wave;
        const length = (fragment.end - fragment.start) * duration;
        const span = length > 0 ? { start, end: start + length } : null;
        return activeRings(cache.onsets, sourceT, values.life, span, MAX_RINGS);
      }
    }
  }
  return beatRings(frame.beat, frame.bpm, values.life, BEATS_PER_BAR, MAX_RINGS);
}
var heroRings = defineHero({
  meta: { id: "builtin.hero.rings", name: "Halo Rings", params: params2 },
  fragment: FRAGMENT,
  setup() {
    const cache = { peaks: null, duration: 0, sensitivity: -1, onsets: [] };
    const uniforms = {
      uRingAge: { value: new Float32Array(MAX_RINGS) },
      uRingStr: { value: new Float32Array(MAX_RINGS) },
      uLife: floatUniform(2.6),
      uMaxR: floatUniform(0.55),
      uThick: floatUniform(0.014),
      uSoften: floatUniform(),
      uDistort: floatUniform(),
      uCoreI: floatUniform(),
      uCoreR: floatUniform(0.05),
      uTheta: floatUniform()
    };
    return {
      uniforms,
      update: (frame, values) => {
        const u = uniforms;
        const rings = scheduleRings(frame, values, cache);
        u.uRingAge.value.fill(0);
        u.uRingStr.value.fill(0);
        rings.forEach((ring, i) => {
          u.uRingAge.value[i] = ring.age;
          u.uRingStr.value[i] = ring.strength;
        });
        const newest = rings[0];
        const flash = newest ? newest.strength * Math.exp(-newest.age * 6) : 0;
        const hit = clamp(Math.max(flash, frame.audio.onset * 0.8), 0, 1);
        u.uLife.value = values.life;
        u.uMaxR.value = values.radius;
        u.uThick.value = values.thickness;
        u.uSoften.value = values.softening;
        u.uDistort.value = values.distort;
        u.uCoreI.value = values.core * (0.45 + 0.75 * hit);
        u.uCoreR.value = 0.035 + 0.05 * hit;
        u.uTheta.value = loopPhase(frame.bar, 4) * Math.PI * 2;
      }
    };
  }
});

// .gen/rings.ts
var rings_default = heroRings;
export {
  rings_default as default
};
