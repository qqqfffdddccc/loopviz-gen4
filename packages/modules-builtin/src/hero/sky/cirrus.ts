import { Vector2 } from "three";
import { clamp, type ParamSchema } from "@loopviz/mod-api";
import { defineHero, floatUniform } from "../define-hero";
import { estimateDuration } from "../ring-schedule";
import { buildWindTrack, LAYER_COUNT, layerDrift, layerEnvelopes, seamBlend, type WindTrack } from "./cirrus-wind";
import { SKY_GLSL } from "./glsl";

export type CirrusParams = {
  depth: number;
  cover: number;
  angle: number;
  speed: number;
  reaction: number;
  fibres: number;
};

const BASE_SPEED = 0.012;
const SPEED_RANGE = 0.1;
const GUST_BASE = 0.7;
const GUST_SPEED_GAIN = 0.8;
const BEAT_RIPPLE_CYCLES = 0.5;

const FRAGMENT = /* glsl */ `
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

const params: ParamSchema<CirrusParams> = {
  depth: { kind: "slider", label: "ГЛУБИНА НЕБА", min: 0, max: 1, step: 0.01, default: 0.7 },
  cover: { kind: "slider", label: "ОБЛАЧНОСТЬ", min: 0, max: 1, step: 0.01, default: 0.55 },
  angle: { kind: "slider", label: "НАПРАВЛЕНИЕ ВЕТРА, °", min: -180, max: 180, step: 1, default: 12 },
  speed: { kind: "slider", label: "СКОРОСТЬ ВЕТРА", min: 0, max: 1, step: 0.01, default: 0.4 },
  reaction: { kind: "slider", label: "РЕАКЦИЯ НА ЗВУК", min: 0, max: 1, step: 0.01, default: 0.9 },
  fibres: { kind: "slider", label: "ВОЛОКНА", min: 0, max: 1, step: 0.01, default: 0.8 },
};

interface WindCache {
  peaks: Float32Array | null;
  duration: number;
  track: WindTrack | null;
}

export const heroCirrus = defineHero({
  meta: { id: "builtin.hero.sky-cirrus", name: "CIRRUS", params },
  fragment: FRAGMENT,
  setup() {
    const cache: WindCache = { peaks: null, duration: 0, track: null };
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
      uBeat: floatUniform(),
    };
    return {
      uniforms,
      update: (frame, values, view) => {
        const u = uniforms;
        const sourceT = (frame.beat * 60) / Math.max(1, frame.bpm);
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
          gust: reaction * (GUST_BASE + GUST_SPEED_GAIN * values.speed),
        };

        const angle = (values.angle * Math.PI) / 180;
        const along = { x: Math.cos(angle), y: Math.sin(angle) };
        // Слои стопкой поперёк ветра, при любом угле басы остаются снизу.
        const flip = -along.x > 0 || (along.x === 0 && along.y < 0) ? -1 : 1;
        const stack = { x: -along.y * flip, y: along.x * flip };
        u.uAlong.value.set(along.x, along.y);
        u.uStack.value.set(stack.x, stack.y);
        u.uHalf.value = 0.5 * (Math.abs(stack.y) + Math.abs(stack.x) * view.aspect);

        u.uDepth.value = values.depth;
        u.uCover.value = values.cover;
        u.uFibre.value = values.fibres;

        u.uEnv.value.set(layerEnvelopes(bands, reaction, env));

        const seam =
          duration === null ? null : seamBlend(sourceT, frame.wave.fragment.start * duration, frame.wave.fragment.end * duration);
        for (let layer = 0; layer < LAYER_COUNT; layer++) {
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
      },
    };
  },
});
