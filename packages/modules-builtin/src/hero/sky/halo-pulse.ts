import type { FrameInput } from "@loopviz/mod-api";
import { activeRings, beatRings, estimateDuration, extractOnsets, type Onset, type RingBirth } from "../ring-schedule";

const BEATS_PER_BAR = 4;
const BEAT_WEIGHT = 0.5;
const BEAT_DECAY = 6;
const FIRST_BEAT_GAIN = 1;
const OTHER_BEAT_GAIN = 0.6;

const clamp01 = (x: number): number => Math.min(1, Math.max(0, Number.isFinite(x) ? x : 0));

/** Огибающая удара доли: мгновенный подъём в начале доли и экспоненциальный спад. Первая доля такта сильнее. */
export function beatPulse(beat: number, beatsPerBar = BEATS_PER_BAR, decay = BEAT_DECAY): number {
  if (!Number.isFinite(beat)) return 0;
  const index = Math.floor(beat);
  const phase = beat - index;
  const slot = ((index % beatsPerBar) + beatsPerBar) % beatsPerBar;
  const gain = slot === 0 ? FIRST_BEAT_GAIN : OTHER_BEAT_GAIN;
  return gain * Math.exp(-phase * decay);
}

/** Импульс гало и паргелиев 0..1: сильнее из онсета анализа и приглушённой сетки долей, чтобы без онсетов небо не замирало. */
export function haloPulse(onset: number, beat: number): number {
  const hit = clamp01(onset);
  return Math.min(1, Math.max(hit, beatPulse(beat) * BEAT_WEIGHT));
}

/** Средний уровень верхних полос 0..1: питает мерцание лучей. */
export function highBandLevel(bands: ArrayLike<number>, count = 3): number {
  const n = bands.length;
  if (n === 0) return 0;
  const take = Math.min(count, n);
  let sum = 0;
  for (let i = n - take; i < n; i++) sum += bands[i] ?? 0;
  return clamp01(sum / take);
}

/** Средний уровень нижних полос 0..1: кик и бас. */
export function lowBandLevel(bands: ArrayLike<number>, count = 2): number {
  const n = bands.length;
  if (n === 0) return 0;
  const take = Math.min(count, n);
  let sum = 0;
  for (let i = 0; i < take; i++) sum += bands[i] ?? 0;
  return clamp01(sum / take);
}

const LOW_BOOST = 1.15;
const LEVEL_BOOST = 1.4;
const HIGH_BOOST = 1.8;
const RING_EXPAND = 0.06;
const BLOOM_LEVEL = 0.5;
const BLOOM_KICK = 0.9;
const CORE_LEVEL = 0.6;
const CORE_KICK = 0.45;

export interface HaloDrive {
  /** RMS 0..1 с усилением. */
  level: number;
  /** Кик: сильнее из нижних полос и импульса онсета/доли, 0..1. */
  kick: number;
  /** Верхние полосы 5..7, 0..1, уже с усилением. */
  sparkle: number;
  /** Множитель радиуса кольца гало: 1 + до 6% на полном кике при react = 1. */
  ringScale: number;
  /** Множитель широкого свечения вокруг солнца, 1 .. ~2.4. */
  bloom: number;
  /** Множитель радиуса ядра солнца, 1 .. ~2.05. */
  coreScale: number;
}

/** Все аудио-реакции солнца как чистая функция кадра. `react` 0..1 масштабирует величину отклика. */
export function haloDrive(
  audio: { rms: number; bands: ArrayLike<number>; onset: number },
  beat: number,
  react: number,
): HaloDrive {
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
    coreScale: 1 + k * (CORE_LEVEL * level + CORE_KICK * kick),
  };
}

export const SHOCKWAVE_LIFE_SEC = 0.6;
export const SHOCKWAVE_MAX = 4;
const SHOCKWAVE_SENSITIVITY = 0.6;
const SHOCKWAVE_R0 = 0.3;
const SHOCKWAVE_R1 = 2.4;
const SHOCKWAVE_FADE_IN = 0.08;

export interface ShockwaveState {
  /** Радиус в долях радиуса гало. */
  radius: number;
  /** Ширина профиля в долях радиуса гало. */
  width: number;
  /** Яркость 0..strength. */
  alpha: number;
}

const DEAD_SHOCKWAVE: ShockwaveState = { radius: 0, width: 0, alpha: 0 };

/** Ударная волна от онсета: быстро растёт (ease-out), расширяется в ширину и гаснет за `life` секунд. */
export function shockwaveState(age: number, strength: number, life = SHOCKWAVE_LIFE_SEC): ShockwaveState {
  const t = age / life;
  if (!(t >= 0 && t < 1) || !(strength > 0)) return DEAD_SHOCKWAVE;
  const ease = 1 - (1 - t) ** 3;
  const fadeIn = Math.min(1, t / SHOCKWAVE_FADE_IN);
  return {
    radius: SHOCKWAVE_R0 + (SHOCKWAVE_R1 - SHOCKWAVE_R0) * ease,
    width: 0.035 + 0.07 * t,
    alpha: Math.min(1, strength) * (1 - t) ** 1.6 * fadeIn * fadeIn * (3 - 2 * fadeIn),
  };
}

export interface ShockwaveBuffers {
  radius: Float32Array;
  width: Float32Array;
  alpha: Float32Array;
}

/** Раскладывает кольца в массивы uniform: радиус и ширина в единицах кадра, лишние слоты обнуляются. */
export function fillShockwaves(
  rings: readonly RingBirth[],
  haloRadius: number,
  gain: number,
  out: ShockwaveBuffers,
  life = SHOCKWAVE_LIFE_SEC,
): void {
  const slots = Math.min(out.radius.length, out.width.length, out.alpha.length);
  for (let i = 0; i < slots; i++) {
    const ring = rings[i];
    const state = ring ? shockwaveState(ring.age, ring.strength * gain, life) : DEAD_SHOCKWAVE;
    out.radius[i] = state.radius * haloRadius;
    out.width[i] = state.width * haloRadius;
    out.alpha[i] = state.alpha;
  }
}

export interface ShockwaveCache {
  peaks: Float32Array | null;
  duration: number;
  onsets: Onset[];
}

export function createShockwaveCache(): ShockwaveCache {
  return { peaks: null, duration: 0, onsets: [] };
}

export type ShockwaveFrame = Pick<FrameInput, "beat" | "bpm" | "loopT"> & {
  wave: Pick<FrameInput["wave"], "peaks" | "progress" | "fragment">;
};

/**
 * Рождения ударных волн как чистая функция кадра. Онсеты берутся из пиков файла и кэшируются по массиву и длительности
 * (кэш хранит только результат функции от данных). Фрагмент замкнут: волны из конца фрагмента доживают в его начале.
 * Без онсетов волна рождается на каждой доле такта.
 */
export function scheduleShockwaves(
  frame: ShockwaveFrame,
  cache: ShockwaveCache,
  life = SHOCKWAVE_LIFE_SEC,
  max = SHOCKWAVE_MAX,
): RingBirth[] {
  const sourceT = (frame.beat * 60) / Math.max(1, frame.bpm);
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
