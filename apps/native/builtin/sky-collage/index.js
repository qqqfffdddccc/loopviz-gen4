// Собрано build.ts из packages/modules-builtin/src/hero/sky/collage.ts. Не править вручную.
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

// ../../../packages/modules-builtin/src/hero/sky/collage-schedule.ts
var BEATS_PER_BAR = 4;
var LAYOUT_BEATS = BEATS_PER_BAR;
var KICK_FRACTION = 0.25;
var FLASH_DECAY = 7;
var STEPS_PER_BEAT = 8;
var GLITCH_TAU_SEC = 0.15;
var BAND_BINS = 16;
function wrap(value, period) {
  return (value % period + period) % period;
}
function clamp01(value) {
  return Math.min(1, Math.max(0, Number.isFinite(value) ? value : 0));
}
function loopBeatCount(loopBars) {
  return Math.max(1, Math.round(loopBars)) * BEATS_PER_BAR;
}
function kickEnvelope(frac) {
  const t = clamp01(frac / KICK_FRACTION);
  return (1 - t) ** 3;
}
function collageBeat(beat, loopBars) {
  const loopBeats = loopBeatCount(loopBars);
  const whole = Math.floor(beat);
  const frac = beat - whole;
  const beatIdx = wrap(whole, loopBeats);
  const downbeat = beatIdx % BEATS_PER_BAR === 0;
  return {
    layout: Math.floor(beatIdx / LAYOUT_BEATS),
    beatIdx,
    kick: kickEnvelope(frac),
    downbeat,
    flash: downbeat ? Math.exp(-frac * FLASH_DECAY) : 0,
    pulse: Math.exp(-frac * 5),
    step: wrap(Math.floor(beat * STEPS_PER_BEAT), loopBeats * STEPS_PER_BEAT)
  };
}
function beatShare(shuffle, downbeat) {
  return downbeat ? 1 : 0.45 + 0.3 * clamp01(shuffle);
}
function beatAmplitude(shuffle, downbeat) {
  return downbeat ? 0.9 : 0.5 + 0.25 * clamp01(shuffle);
}
function tileLevels(density) {
  const d = Math.min(1, Math.max(0, density));
  return 2 + Math.round(d * 4);
}
function loudness(value, gain = 3.5) {
  return 1 - Math.exp(-gain * clamp01(value));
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
function onsetEnvelope(onsets, nowSec, span, tau = GLITCH_TAU_SEC) {
  const reach = tau * 6;
  const notBefore = span ? span.start : -Infinity;
  let env = 0;
  for (let i = lastIndexAtOrBefore(onsets, nowSec, true);i >= 0; i--) {
    const onset = onsets[i];
    if (!onset || onset.time < notBefore)
      break;
    const age = nowSec - onset.time;
    if (age > reach)
      break;
    env = Math.max(env, onset.strength * Math.exp(-age / tau));
  }
  const length = span ? span.end - span.start : 0;
  if (span && length > 0) {
    for (let i = lastIndexAtOrBefore(onsets, span.end, false);i >= 0; i--) {
      const onset = onsets[i];
      if (!onset || onset.time < span.start)
        break;
      const age = nowSec - onset.time + length;
      if (age > reach)
        break;
      if (onset.time <= nowSec)
        continue;
      env = Math.max(env, onset.strength * Math.exp(-age / tau));
    }
  }
  return clamp01(env);
}
function bandLevels(source, out) {
  const n = source.length;
  const bins = out.length;
  for (let i = 0;i < bins; i++) {
    if (n === 0) {
      out[i] = 0;
      continue;
    }
    const from = Math.min(n - 1, Math.floor(i * n / bins));
    const to = Math.max(from + 1, Math.floor((i + 1) * n / bins));
    let sum = 0;
    let peak = 0;
    for (let j = from;j < to; j++) {
      const v = clamp01(source[j] ?? 0);
      sum += v;
      peak = Math.max(peak, v);
    }
    const level = 0.5 * (sum / (to - from) + peak);
    const tilt = 1 + 1.4 * (i / Math.max(1, bins - 1));
    out[i] = loudness(level * tilt, 2.6);
  }
  return out;
}
function collageReaction(input) {
  const k = clamp01(input.reaction);
  const level = loudness(input.rms);
  return {
    exposure: k * (-0.03 + 0.28 * level),
    lineAlpha: clamp01(0.4 + 0.5 * k * level),
    lineWidth: 1 + 1.3 * k * level,
    sparkle: k * loudness(input.highs, 4.5),
    glitch: k * clamp01(input.onset),
    beatGain: k * (0.65 + 0.35 * level)
  };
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

// ../../../packages/modules-builtin/src/hero/sky/collage.ts
var MAX_LEVELS = 6;
var ONSET_SENSITIVITY = 0.6;
var FRAGMENT = `
${SKY_GLSL}
uniform float uTheta;
uniform float uLayout;
uniform float uBeatIdx;
uniform float uKick;
uniform float uShare;
uniform float uAmp;
uniform float uFlash;
uniform float uDepth;
uniform float uShuffle;
uniform float uReact;
uniform float uDrift;
uniform float uExposure;
uniform float uLineAlpha;
uniform float uLineWidth;
uniform float uSparkle;
uniform float uGlitch;
uniform float uStep;
uniform float uBand[${BAND_BINS}];
uniform float uHpx;
uniform int uLevels;

// Раскладка плиток: рекурсивное деление зоны на прямоугольники. Результат зависит только от seed и точки.
void findTile(vec2 p, float seed, out vec2 lo, out vec2 hi, out float id) {
  lo = vec2(-0.5 * uAspect, -0.5);
  hi = -lo;
  id = seed * 13.0 + 1.0;
  for (int i = 0; i < ${MAX_LEVELS}; i++) {
    if (i >= uLevels) break;
    vec2 size = hi - lo;
    float k = float(i);
    vec3 h = vec3(hash12(vec2(id, k + 0.5)), hash12(vec2(id, k + 7.5)), hash12(vec2(id, k + 19.5)));
    if (i >= 2 && h.x < 0.2) break;
    bool vertical = h.y < size.x / (size.x + size.y);
    float t = 0.5 + (h.z - 0.5) * 0.86;
    float side;
    if (vertical) {
      float cut = lo.x + size.x * t;
      side = step(cut, p.x);
      if (side > 0.5) lo.x = cut; else hi.x = cut;
    } else {
      float cut = lo.y + size.y * t;
      side = step(cut, p.y);
      if (side > 0.5) lo.y = cut; else hi.y = cut;
    }
    id = hash12(vec2(id * 1.3 + side * 5.0, k + 3.0)) * 97.0 + 1.0;
  }
}

// Участвует ли плитка в ударе текущей доли: доля плиток растёт с uShuffle, на первой доле такта двигаются все.
float beatOn(float id) {
  return step(hash12(vec2(id * 1.7 + 0.3, uBeatIdx * 3.1 + 5.0)), uShare);
}

// Сдвиг содержимого плитки на ударе доли: доли её размера, возврат на место по кривой uKick.
vec2 beatJump(float id, vec2 size) {
  vec3 h = vec3(hash22(vec2(id * 0.9 + 2.0, uBeatIdx * 1.7 + 9.0)), hash12(vec2(id * 2.3 + 1.0, uBeatIdx * 2.9 + 4.0)));
  float ang = TAU * h.x;
  vec2 dir = vec2(cos(ang), 0.6 * sin(ang));
  float mag = 0.6 + 0.4 * h.z;
  return dir * mag * max(size, vec2(0.2)) * uAmp * uKick * beatOn(id);
}

// xyz: цвет, w: насколько точка близка к краю облака (для искр).
vec4 skyAt(vec2 q, vec2 drift, float detail) {
  vec3 base = skyGradient(q.y * 0.9, uDepth);

  vec2 u = vec2(q.x * 1.5, q.y * 2.7) + drift + vec2(7.3, 2.1);
  float n = fbm(u, 0.0, 5);
  float bias = -q.y * 0.55 + 0.04;
  float thick = n * detail + bias;
  float cover = smoothstep(-0.06, 0.24, thick);
  float core = smoothstep(0.1, 0.75, thick);

  float n2 = fbm(u + vec2(-0.09, 0.11), 0.0, 4);
  float side = clamp(0.55 + (n - n2) * 2.6, 0.0, 1.0);
  vec3 lit = skyCloudLit();
  vec3 shade = skyCloudShade(uDepth);
  float body = (0.3 + 0.7 * core) * (0.55 + 0.45 * smoothstep(0.3, -0.5, q.y));
  vec3 cloud = mix(shade, lit, mix(1.0, side, body));

  vec2 sunP = vec2(0.06 * uAspect, 0.1);
  float sd = length(q - sunP);
  float sun = exp(-sd * sd * 70.0) + 0.3 * exp(-sd * 4.5);
  float rays = exp(-abs(q.y - sunP.y) * 22.0) * 0.25 * exp(-abs(q.x - sunP.x) * 1.5);

  vec3 col = mix(base, cloud, cover);
  col = mix(col, lit, clamp((sun + rays) * 0.55, 0.0, 1.0));
  return vec4(col, clamp(4.0 * cover * (1.0 - cover), 0.0, 1.0));
}

// Расстояние до ближайшего внутреннего края плитки; dx смещает проверку по x для цветового расслоения.
float edgeDist(vec2 p, vec2 lo, vec2 hi, float dx) {
  vec2 outerLo = vec2(-0.5 * uAspect, -0.5);
  vec2 outerHi = -outerLo;
  float px = p.x + dx;
  return min(
    min(lo.x > outerLo.x + 1e-4 ? abs(px - lo.x) : 1.0, hi.x < outerHi.x - 1e-4 ? abs(hi.x - px) : 1.0),
    min(lo.y > outerLo.y + 1e-4 ? abs(p.y - lo.y) : 1.0, hi.y < outerHi.y - 1e-4 ? abs(hi.y - p.y) : 1.0));
}

float lineMask(float d, float w) {
  return 1.0 - smoothstep(w, 2.4 * w, d);
}

void main() {
  vec2 p0 = heroCoord();

  // Глитч по онсету: горизонтальные полосы сдвигают и плитки, и линии рамок.
  float slice = floor((p0.y + 0.5) * 30.0);
  float sliceOn = step(0.45, hash12(vec2(slice + 41.0, uStep * 0.73 + 11.0)));
  float slide = (hash12(vec2(slice, uStep * 1.37 + 3.0)) - 0.5) * 2.0 * 0.08 * uGlitch * sliceOn;
  vec2 p = p0 + vec2(slide, 0.0);

  vec2 lo;
  vec2 hi;
  float id;
  findTile(p, uLayout, lo, hi, id);
  vec2 c = 0.5 * (lo + hi);
  vec2 size = hi - lo;

  float bin = floor(clamp(0.35 * (c.x / uAspect + 0.5) + 0.65 * hash12(vec2(id, 81.0)), 0.0, 0.999) * float(${BAND_BINS}));
  float band = uBand[int(bin)];

  float moved = step(hash12(vec2(id, 12.0)), uShuffle * 0.6);
  float rescaled = step(hash12(vec2(id, 23.0)), 0.3 + 0.4 * uShuffle) * moved;
  float soft = step(hash12(vec2(id, 24.0)), 0.16 + 0.1 * uShuffle);
  vec2 stat = (hash22(vec2(id, 21.0)) - 0.5) * vec2(0.55, 0.28) * moved;
  float zoom = mix(1.0, exp((hash12(vec2(id, 22.0)) - 0.5) * 1.1), rescaled);
  zoom *= mix(1.0, 0.14, soft);
  zoom *= 1.0 - 0.3 * band * uReact;

  vec2 bandOff = (hash22(vec2(id, 71.0)) - 0.5) * 2.0 * max(size, vec2(0.2)) * 0.22 * band * uReact;
  vec2 q = c + (p - c) * zoom + stat + beatJump(id, size) + bandOff;

  float own = step(hash12(vec2(id, 41.0)), 0.4);
  float phi = TAU * hash12(vec2(id, 42.0)) * own;
  float ang = uTheta + phi;
  vec2 drift = uDrift * vec2(cos(ang), sin(ang));

  vec4 sky = skyAt(q, drift, mix(1.0, 0.55, soft));
  vec3 col = sky.rgb;

  float tone = (hash12(vec2(id, 51.0)) - 0.5) * 0.1 * (0.4 + uShuffle);
  col += tone;

  float lift = (band - 0.3) * 0.34 * uReact;
  col = lift > 0.0 ? mix(col, vec3(1.0), lift) : col * (1.0 + 0.9 * lift);

  col += uKick * beatOn(id) * uReact * 0.08;
  col = mix(col, vec3(1.0), uFlash * (0.35 + 0.25 * hash12(vec2(id, 52.0))));

  float flick = sin(uTheta * (2.0 + floor(hash12(vec2(id, 53.0)) * 3.0)) + hash12(vec2(id, 54.0)) * TAU);
  col += uSparkle * 0.045 * flick;

  vec2 sparkP = q * vec2(90.0, 160.0) + vec2(uStep * 7.13, uStep * 3.71);
  col += uSparkle * 0.6 * smoothstep(0.3, 0.85, gnoise(sparkP, 0.0)) * (0.25 + 0.75 * sky.w) * (1.0 - soft);

  float px = 1.0 / max(uHpx, 1.0);
  float w = px * uLineWidth;
  float shown = step(hash12(vec2(id, 61.0)), 0.5);
  float line = lineMask(edgeDist(p, lo, hi, 0.0), w) * shown;
  col = mix(col, vec3(1.0), line * uLineAlpha);

  float split = 0.012 * uGlitch;
  float fringe = max(lineMask(edgeDist(p, lo, hi, split), w), lineMask(edgeDist(p, lo, hi, -split), w)) * shown * (1.0 - line);
  col = mix(col, uAccent, fringe * clamp(uGlitch * 1.4, 0.0, 1.0) * 0.55);

  col = uExposure > 0.0 ? mix(col, vec3(1.0), uExposure) : col * (1.0 + uExposure);
  gl_FragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
}
`;
var params2 = {
  depth: { kind: "slider", label: "ГЛУБИНА НЕБА", min: 0, max: 1, step: 0.01, default: 0.5 },
  density: { kind: "slider", label: "ПЛОТНОСТЬ ПЛИТОК", min: 0, max: 1, step: 0.01, default: 0.5 },
  shuffle: { kind: "slider", label: "СДВИГ ПЛИТОК", min: 0, max: 1, step: 0.01, default: 0.5 },
  reaction: { kind: "slider", label: "РЕАКЦИЯ НА ЗВУК", min: 0, max: 1, step: 0.01, default: 0.8 },
  speed: { kind: "slider", label: "СКОРОСТЬ ОБЛАКОВ", min: 0, max: 1, step: 0.01, default: 0.35 },
  loopBars: { kind: "slider", label: "ПЕТЛЯ ДВИЖЕНИЯ, ТАКТОВ", min: 1, max: 8, step: 1, default: 4 }
};
var heroSkyCollage = defineHero({
  meta: { id: "builtin.hero.sky-collage", name: "SKY COLLAGE", params: params2 },
  fragment: FRAGMENT,
  setup() {
    const cache = { peaks: null, duration: 0, onsets: [] };
    const uniforms = {
      uTheta: floatUniform(),
      uLayout: floatUniform(),
      uBeatIdx: floatUniform(),
      uKick: floatUniform(),
      uShare: floatUniform(0.5),
      uAmp: floatUniform(),
      uFlash: floatUniform(),
      uDepth: floatUniform(0.35),
      uShuffle: floatUniform(),
      uReact: floatUniform(),
      uDrift: floatUniform(),
      uExposure: floatUniform(),
      uLineAlpha: floatUniform(0.4),
      uLineWidth: floatUniform(1),
      uSparkle: floatUniform(),
      uGlitch: floatUniform(),
      uStep: floatUniform(),
      uBand: { value: new Float32Array(BAND_BINS) },
      uHpx: floatUniform(1000),
      uLevels: { value: 4 }
    };
    const fileOnsetLevel = (beat, bpm, loopT, progress, peaks, span) => {
      const sourceT = beat * 60 / Math.max(1, bpm);
      const duration = estimateDuration(sourceT, progress);
      if (duration === null)
        return 0;
      if (cache.peaks !== peaks || cache.duration !== duration) {
        cache.peaks = peaks;
        cache.duration = duration;
        cache.onsets = extractOnsets(peaks, duration, ONSET_SENSITIVITY);
      }
      if (cache.onsets.length === 0)
        return 0;
      const length = (span[1] - span[0]) * duration;
      const start = sourceT - loopT;
      return onsetEnvelope(cache.onsets, sourceT, length > 0 ? { start, end: start + length } : null);
    };
    return {
      uniforms,
      update: (frame, values, view) => {
        const u = uniforms;
        const { bands, spectrum, rms, onset } = frame.audio;
        const k = clamp(values.reaction, 0, 1);
        const highs = clamp(((bands[5] ?? 0) + (bands[6] ?? 0) + (bands[7] ?? 0)) / 3, 0, 1);
        const step = collageBeat(frame.beat, values.loopBars);
        const { wave } = frame;
        const fileOnset = fileOnsetLevel(frame.beat, frame.bpm, frame.loopT, wave.progress, wave.peaks, [wave.fragment.start, wave.fragment.end]);
        const react = collageReaction({ rms, highs, onset: Math.max(fileOnset, clamp(onset, 0, 1)), reaction: k });
        bandLevels(spectrum.length > 0 ? spectrum : bands, u.uBand.value);
        u.uTheta.value = loopPhase(frame.bar, values.loopBars) * Math.PI * 2;
        u.uLayout.value = step.layout;
        u.uBeatIdx.value = step.beatIdx;
        u.uKick.value = step.kick;
        u.uShare.value = beatShare(values.shuffle, step.downbeat);
        u.uAmp.value = beatAmplitude(values.shuffle, step.downbeat) * react.beatGain;
        u.uFlash.value = step.flash * k;
        u.uDepth.value = values.depth;
        u.uShuffle.value = values.shuffle;
        u.uReact.value = k;
        u.uDrift.value = 0.1 + 0.7 * values.speed;
        u.uExposure.value = react.exposure;
        u.uLineAlpha.value = react.lineAlpha;
        u.uLineWidth.value = react.lineWidth;
        u.uSparkle.value = react.sparkle;
        u.uGlitch.value = react.glitch;
        u.uStep.value = step.step;
        u.uHpx.value = view.h;
        u.uLevels.value = tileLevels(values.density);
      }
    };
  }
});

// .gen/sky-collage.ts
var sky_collage_default = heroSkyCollage;
export {
  sky_collage_default as default
};
