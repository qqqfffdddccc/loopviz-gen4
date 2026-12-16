// Собрано build.ts из packages/modules-builtin/src/hero/sky/cirrus.ts. Не править вручную.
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
// ../../../packages/mod-api/src/math.ts
function clamp(value, min, max) {
  return Math.min(max, Math.max(min, value));
}
// shim/define-hero.ts
function floatUniform(value = 0) {
  return { value };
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

// ../../../packages/modules-builtin/src/hero/sky/cirrus-wind.ts
var LAYER_COUNT = 6;
var LAYER_BANDS = [[0], [1], [2, 3], [4], [5], [6, 7]];
var LAYER_GAIN = [1, 1.1, 1.3, 1.6, 1.9, 2.3];
var REST_LEVEL = 0.45;
var LAYER_SPEED = [0.5, 0.75, 1, 1.3, 1.7, 2.2];
var LAYER_GUST_DISTANCE = [0.2, 0.26, 0.34, 0.44, 0.58, 0.76];
var LAYER_GUST_TAU = [0.26, 0.24, 0.22, 0.2, 0.18, 0.16];
function layerValue(table, layer) {
  return table[Math.min(LAYER_COUNT - 1, Math.max(0, layer))] ?? 1;
}
function layerEnvelopes(bands, reaction, out) {
  const k = Math.min(1, Math.max(0, reaction));
  for (let layer = 0;layer < LAYER_COUNT; layer++) {
    const indices = LAYER_BANDS[layer] ?? [];
    let sum = 0;
    for (const index of indices)
      sum += Math.min(1, Math.max(0, bands[index] ?? 0));
    const level = indices.length > 0 ? sum / indices.length : 0;
    const driven = Math.min(1, Math.sqrt(level) * layerValue(LAYER_GAIN, layer));
    out[layer] = REST_LEVEL + k * (driven - REST_LEVEL);
  }
  return out;
}
var SMOOTH_SEC = 0.5;
var ENV_CEIL = 3;
var GUST_SENSITIVITY = 0.5;
var MIN_POINTS = 8;
function buildWindTrack(peaks, durationSec) {
  const count = Math.floor(peaks.length / 2);
  if (count < MIN_POINTS || !(durationSec > 0))
    return null;
  const perSec = count / durationSec;
  const dt = 1 / perSec;
  const raw = new Float32Array(count);
  const prefix = new Float64Array(count + 1);
  for (let i = 0;i < count; i++) {
    raw[i] = Math.max(Math.abs(peaks[2 * i] ?? 0), Math.abs(peaks[2 * i + 1] ?? 0));
    prefix[i + 1] = (prefix[i] ?? 0) + (raw[i] ?? 0);
  }
  const half = Math.max(1, Math.round(SMOOTH_SEC * perSec / 2));
  const smooth = new Float32Array(count);
  let total = 0;
  for (let i = 0;i < count; i++) {
    const from = Math.max(0, i - half);
    const to = Math.min(count, i + half + 1);
    smooth[i] = ((prefix[to] ?? 0) - (prefix[from] ?? 0)) / (to - from);
    total += smooth[i] ?? 0;
  }
  const mean = total / count;
  const env = new Float32Array(count);
  let acc = 0;
  for (let i = 0;i < count; i++) {
    const level = mean > 0.0001 ? Math.min(ENV_CEIL, (smooth[i] ?? 0) / mean) : 1;
    env[i] = acc;
    acc += level * dt;
  }
  const impulses = new Float32Array(count);
  for (const onset of extractOnsets(peaks, durationSec, GUST_SENSITIVITY)) {
    const index = Math.min(count - 1, Math.max(0, Math.round(onset.time * perSec)));
    impulses[index] = (impulses[index] ?? 0) + onset.strength;
  }
  const gusts = [];
  for (let layer = 0;layer < LAYER_COUNT; layer++) {
    const decay = Math.exp(-dt / layerValue(LAYER_GUST_TAU, layer));
    const kick = layerValue(LAYER_GUST_DISTANCE, layer) * (1 - decay) / dt;
    const gust = new Float32Array(count);
    let speed = 0;
    let shift = 0;
    for (let i = 0;i < count; i++) {
      speed = speed * decay + (impulses[i] ?? 0) * kick;
      gust[i] = shift;
      shift += speed * dt;
    }
    gusts.push(gust);
  }
  return { perSec, env, gusts };
}
function sample(curve, perSec, t, tailRate) {
  const last = curve.length - 1;
  const x = t * perSec;
  if (x >= last)
    return (curve[last] ?? 0) + (t - last / perSec) * tailRate;
  const i = Math.floor(x);
  const a = curve[i] ?? 0;
  const b = curve[i + 1] ?? a;
  return a + (b - a) * (x - i);
}
function windDrift(track, sourceT, reaction) {
  const t = Math.max(0, sourceT);
  if (!track)
    return t;
  const k = Math.min(1, Math.max(0, reaction));
  return t + k * (sample(track.env, track.perSec, t, 1) - t);
}
function gustShear(track, sourceT, layer, amount) {
  if (!track)
    return 0;
  const curve = track.gusts[Math.min(LAYER_COUNT - 1, Math.max(0, layer))];
  if (!curve)
    return 0;
  return Math.max(0, amount) * sample(curve, track.perSec, Math.max(0, sourceT), 0);
}
function layerDrift(track, sourceT, layer, wind) {
  return wind.speed * layerValue(LAYER_SPEED, layer) * windDrift(track, sourceT, wind.reaction) + gustShear(track, sourceT, layer, wind.gust);
}
var SEAM_SHARE = 0.2;
var SEAM_MAX_SEC = 2.5;
function seamBlend(sourceT, fragStartSec, fragEndSec) {
  const length = fragEndSec - fragStartSec;
  if (!(length > 0) || !Number.isFinite(sourceT))
    return null;
  const window = Math.min(SEAM_MAX_SEC, length * SEAM_SHARE);
  const x = Math.min(1, Math.max(0, (sourceT - (fragEndSec - window)) / window));
  return { weight: x * x * (3 - 2 * x), shiftedT: sourceT - length };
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

// ../../../packages/modules-builtin/src/hero/sky/cirrus.ts
var BASE_SPEED = 0.012;
var SPEED_RANGE = 0.1;
var GUST_BASE = 0.7;
var GUST_SPEED_GAIN = 0.8;
var BEAT_RIPPLE_CYCLES = 0.5;
var FRAGMENT = `
${SKY_GLSL}
#define LAYERS ${LAYER_COUNT}
uniform float uDepth;
uniform float uCover;
uniform float uFibre;
uniform vec2 uAlong;
uniform vec2 uStack;
uniform float uHalf;
uniform float uEnv[LAYERS];
uniform float uDrift[LAYERS];
uniform float uDriftB[LAYERS];
uniform float uSeam;
uniform float uRms;
uniform float uPulse;
uniform float uBeat;

// Один слой полосы: x вдоль ветра, ly в единицах шага слоёв от его оси. Возвращает (прозрачность, освещённость).
vec2 cirrusStreaks(float along, float ly, float sp, float env, float drift, float seed, float rippleShift) {
  float x = along - drift;

  // Ось полосы плавно виляет, а хвосты загибаются: так получаются перья, а не ровные линии.
  float bend = fbm(vec2(x * 0.9 + seed, seed * 0.37), 0.0, 2);
  float lyc = ly - 0.34 * bend;
  float hw = mix(0.2, 0.52, env);
  float prof = exp(-2.2 * lyc * lyc / (hw * hw));
  if (prof < 0.015) return vec2(0.0);

  float yv = lyc * sp;
  // Косой сдвиг вдоль x растёт с отходом от оси: волокна расходятся веером.
  float comb = x + 2.4 * yv * bend;

  float body = fbm(vec2(comb * 1.25 + seed * 1.7, yv * 11.0), 0.0, 3);
  float m = body + 1.15 * (prof - 0.5);
  float thr = mix(0.5, -0.05, env) - 0.55 * (uCover - 0.55);
  float dens = smoothstep(thr, thr + 0.38, m);

  float fib = fbm(vec2(comb * 1.7 + seed, (yv + 0.04 * bend) * 95.0), 0.0, 3);
  float sharp = uFibre * (0.4 + 0.6 * env);
  float strand = smoothstep(-0.28 + 0.3 * sharp, 0.32, fib * (1.0 + 1.1 * env));
  float alpha = dens * mix(1.0, strand * 1.35, sharp);
  alpha *= 0.55 + 0.65 * env;

  // Световая рябь бежит вдоль прядей на каждый бит и тает до следующего.
  float ripple = 0.5 + 0.5 * sin(TAU * (along * 0.8 - uBeat + rippleShift));
  ripple *= ripple;
  float edge = dens * (1.0 - dens) * 4.0;
  float lit = 0.42 + 0.4 * strand + 0.22 * env + 0.3 * edge * uRms + uPulse * ripple * 0.5 - 0.22 * dens * (1.0 - strand) * (1.0 - 0.5 * env);
  return vec2(clamp(alpha, 0.0, 1.0), clamp(lit, 0.0, 1.0));
}

vec3 cirrusSky(vec2 p, bool useB) {
  float along = dot(p, uAlong);
  float across = dot(p, uStack);
  float sp = 2.0 * uHalf / float(LAYERS);
  float level = (across + uHalf) / sp;
  int i0 = int(floor(level - 0.5));

  float keep = 1.0;
  float litSum = 0.0;
  float alphaSum = 0.0;
  for (int i = 0; i < LAYERS; i++) {
    if (i < i0 || i > i0 + 1) continue;
    float ly = level - (float(i) + 0.5);
    float drift = useB ? uDriftB[i] : uDrift[i];
    vec2 s = cirrusStreaks(along, ly, sp, uEnv[i], drift, float(i) * 17.3 + 3.1, float(i) * 0.13);
    keep *= 1.0 - s.x;
    litSum += s.x * s.y;
    alphaSum += s.x;
  }
  float alpha = 1.0 - keep;
  float lit = alphaSum > 1e-4 ? litSum / alphaSum : 0.0;

  vec3 sky = skyGradient(p.y, uDepth) + vec3(0.025 * uRms);
  vec3 shade = mix(skyCloudShade(uDepth), vec3(1.0), 0.3);
  vec3 cloud = mix(shade, skyCloudLit(), lit);
  cloud += uGlow * 0.05 * uRms;
  return mix(sky, cloud, alpha);
}

void main() {
  vec2 p = heroCoord();
  vec3 col = cirrusSky(p, false);
  // У шва повтора фрагмента вторая копия поля с дрейфом на длину фрагмента раньше растворяет скачок дрейфа.
  if (uSeam > 0.001) col = mix(col, cirrusSky(p, true), uSeam);
  col += (hash12(gl_FragCoord.xy) - 0.5) / 255.0;
  gl_FragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
}
`;
var params2 = {
  depth: { kind: "slider", label: "ГЛУБИНА НЕБА", min: 0, max: 1, step: 0.01, default: 0.7 },
  cover: { kind: "slider", label: "ОБЛАЧНОСТЬ", min: 0, max: 1, step: 0.01, default: 0.55 },
  angle: { kind: "slider", label: "НАПРАВЛЕНИЕ ВЕТРА, °", min: -180, max: 180, step: 1, default: 12 },
  speed: { kind: "slider", label: "СКОРОСТЬ ВЕТРА", min: 0, max: 1, step: 0.01, default: 0.4 },
  reaction: { kind: "slider", label: "РЕАКЦИЯ НА ЗВУК", min: 0, max: 1, step: 0.01, default: 0.9 },
  fibres: { kind: "slider", label: "ВОЛОКНА", min: 0, max: 1, step: 0.01, default: 0.8 }
};
var heroCirrus = defineHero({
  meta: { id: "builtin.hero.sky-cirrus", name: "CIRRUS", params: params2 },
  fragment: FRAGMENT,
  setup() {
    const cache = { peaks: null, duration: 0, track: null };
    const env = new Float32Array(LAYER_COUNT);
    const uniforms = {
      uDepth: floatUniform(0.7),
      uCover: floatUniform(0.55),
      uFibre: floatUniform(0.8),
      uAlong: { value: new Vector2(1, 0) },
      uStack: { value: new Vector2(0, 1) },
      uHalf: floatUniform(0.5),
      uEnv: { value: new Float32Array(LAYER_COUNT) },
      uDrift: { value: new Float32Array(LAYER_COUNT) },
      uDriftB: { value: new Float32Array(LAYER_COUNT) },
      uSeam: floatUniform(),
      uRms: floatUniform(),
      uPulse: floatUniform(),
      uBeat: floatUniform()
    };
    return {
      uniforms,
      update: (frame, values, view) => {
        const u = uniforms;
        const sourceT = frame.beat * 60 / Math.max(1, frame.bpm);
        const duration = estimateDuration(sourceT, frame.wave.progress);
        if (duration !== null) {
          const { peaks } = frame.wave;
          if (cache.peaks !== peaks || cache.duration !== duration) {
            cache.peaks = peaks;
            cache.duration = duration;
            cache.track = buildWindTrack(peaks, duration);
          }
        }
        const reaction = values.reaction;
        const { bands, rms, onset } = frame.audio;
        const wind = {
          reaction,
          speed: BASE_SPEED + SPEED_RANGE * values.speed,
          gust: reaction * (GUST_BASE + GUST_SPEED_GAIN * values.speed)
        };
        const angle = values.angle * Math.PI / 180;
        const along = { x: Math.cos(angle), y: Math.sin(angle) };
        const flip = -along.x > 0 || along.x === 0 && along.y < 0 ? -1 : 1;
        const stack = { x: -along.y * flip, y: along.x * flip };
        u.uAlong.value.set(along.x, along.y);
        u.uStack.value.set(stack.x, stack.y);
        u.uHalf.value = 0.5 * (Math.abs(stack.y) + Math.abs(stack.x) * view.aspect);
        u.uDepth.value = values.depth;
        u.uCover.value = values.cover;
        u.uFibre.value = values.fibres;
        u.uEnv.value.set(layerEnvelopes(bands, reaction, env));
        const seam = duration === null ? null : seamBlend(sourceT, frame.wave.fragment.start * duration, frame.wave.fragment.end * duration);
        for (let layer = 0;layer < LAYER_COUNT; layer++) {
          const drift = layerDrift(cache.track, sourceT, layer, wind);
          u.uDrift.value[layer] = drift;
          u.uDriftB.value[layer] = seam ? layerDrift(cache.track, seam.shiftedT, layer, wind) : drift;
        }
        u.uSeam.value = seam ? seam.weight : 0;
        const beatPhase = frame.beat - Math.floor(frame.beat);
        const beatPulse = (1 - beatPhase) ** 3;
        u.uBeat.value = frame.beat * BEAT_RIPPLE_CYCLES;
        u.uPulse.value = reaction * clamp(Math.max(beatPulse * 0.7, onset), 0, 1);
        u.uRms.value = reaction * clamp(rms, 0, 1);
      }
    };
  }
});

// .gen/sky-cirrus.ts
var sky_cirrus_default = heroCirrus;
export {
  sky_cirrus_default as default
};
