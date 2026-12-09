import type { FragmentSpan, Onset } from "../ring-schedule";

export const BEATS_PER_BAR = 4;
/** Раскладка плиток целиком пересобирается на первой доле каждого такта. */
export const LAYOUT_BEATS = BEATS_PER_BAR;
/** Доля доли, за которую сдвинутые плитки возвращаются на место. */
export const KICK_FRACTION = 0.25;
/** Затухание вспышки на первой доле такта: exp(-frac * FLASH_DECAY). */
export const FLASH_DECAY = 7;
/** Шагов мерцания и глитча на долю. */
export const STEPS_PER_BEAT = 8;
/** Постоянная затухания глитча по онсету, секунды. */
export const GLITCH_TAU_SEC = 0.15;
export const BAND_BINS = 16;

export interface CollageBeat {
  /** Номер раскладки плиток внутри петли: seed для шейдера, меняется на первой доле такта. */
  layout: number;
  /** Индекс текущей доли внутри петли: seed смещений плиток. */
  beatIdx: number;
  /** 1 в момент удара доли, easeOutCubic к 0 за KICK_FRACTION доли. */
  kick: number;
  /** Первая доля такта. */
  downbeat: boolean;
  /** 1 на первой доле такта и быстро затухает, на остальных долях 0. */
  flash: number;
  /** 1 в момент удара и затухает к концу доли. */
  pulse: number;
  /** Номер шага мерцания и глитча внутри петли: seed для шейдера. */
  step: number;
}

function wrap(value: number, period: number): number {
  return ((value % period) + period) % period;
}

function clamp01(value: number): number {
  return Math.min(1, Math.max(0, Number.isFinite(value) ? value : 0));
}

export function loopBeatCount(loopBars: number): number {
  return Math.max(1, Math.round(loopBars)) * BEATS_PER_BAR;
}

/** Ступенчатый подъём в начале доли и плавный возврат: 1 при frac = 0, 0 при frac >= KICK_FRACTION. */
export function kickEnvelope(frac: number): number {
  const t = clamp01(frac / KICK_FRACTION);
  return (1 - t) ** 3;
}

/**
 * Расписание перестановок плиток как чистая функция долей. Индексы свёрнуты по длине петли,
 * поэтому кадр на стыке петли совпадает с кадром на её начале: сетка тактов замкнута.
 */
export function collageBeat(beat: number, loopBars: number): CollageBeat {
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
    step: wrap(Math.floor(beat * STEPS_PER_BEAT), loopBeats * STEPS_PER_BEAT),
  };
}

/** Доля плиток, уезжающих на этой доле: не меньше 45%, на первой доле такта все. */
export function beatShare(shuffle: number, downbeat: boolean): number {
  return downbeat ? 1 : 0.45 + 0.3 * clamp01(shuffle);
}

/** Сдвиг содержимого плитки в долях её размера (в шейдере с нижним порогом размера). */
export function beatAmplitude(shuffle: number, downbeat: boolean): number {
  return downbeat ? 0.9 : 0.5 + 0.25 * clamp01(shuffle);
}

/** Число уровней деления раскладки по ползунку плотности 0..1: от крупных плит до мелкой мозаики. */
export function tileLevels(density: number): number {
  const d = Math.min(1, Math.max(0, density));
  return 2 + Math.round(d * 4);
}

/** Громкость как ощущаемый уровень 0..1: быстро растёт на тихом, насыщается на громком. */
export function loudness(value: number, gain = 3.5): number {
  return 1 - Math.exp(-gain * clamp01(value));
}

function lastIndexAtOrBefore(onsets: readonly Onset[], time: number, inclusive: boolean): number {
  let lo = 0;
  let hi = onsets.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    const value = onsets[mid]?.time ?? Infinity;
    if (inclusive ? value <= time : value < time) lo = mid + 1;
    else hi = mid;
  }
  return lo - 1;
}

/**
 * Огибающая глитча 0..1 по онсетам файла: сильнейший недавний удар с экспоненциальным спадом за tau секунд.
 * Онсеты в конце фрагмента доживают после стыка петли, поэтому кадр на стыке совпадает с продолжением.
 */
export function onsetEnvelope(
  onsets: readonly Onset[],
  nowSec: number,
  span: FragmentSpan | null,
  tau = GLITCH_TAU_SEC,
): number {
  const reach = tau * 6;
  const notBefore = span ? span.start : -Infinity;
  let env = 0;

  for (let i = lastIndexAtOrBefore(onsets, nowSec, true); i >= 0; i--) {
    const onset = onsets[i];
    if (!onset || onset.time < notBefore) break;
    const age = nowSec - onset.time;
    if (age > reach) break;
    env = Math.max(env, onset.strength * Math.exp(-age / tau));
  }

  const length = span ? span.end - span.start : 0;
  if (span && length > 0) {
    for (let i = lastIndexAtOrBefore(onsets, span.end, false); i >= 0; i--) {
      const onset = onsets[i];
      if (!onset || onset.time < span.start) break;
      const age = nowSec - onset.time + length;
      if (age > reach) break;
      if (onset.time <= nowSec) continue;
      env = Math.max(env, onset.strength * Math.exp(-age / tau));
    }
  }
  return clamp01(env);
}

/**
 * 16 уровней полос 0..1 из спектра (или из 8 полос): среднее вместе с пиком группы, наклон усиливает верх,
 * затем мягкое сжатие. Пишет в `out`, чтобы не выделять память на каждый кадр.
 */
export function bandLevels(source: ArrayLike<number>, out: Float32Array): Float32Array {
  const n = source.length;
  const bins = out.length;
  for (let i = 0; i < bins; i++) {
    if (n === 0) {
      out[i] = 0;
      continue;
    }
    const from = Math.min(n - 1, Math.floor((i * n) / bins));
    const to = Math.max(from + 1, Math.floor(((i + 1) * n) / bins));
    let sum = 0;
    let peak = 0;
    for (let j = from; j < to; j++) {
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

export interface ReactionInput {
  /** 0..1 */
  rms: number;
  /** Средний уровень полос 5..7, 0..1. */
  highs: number;
  /** Огибающая онсета 0..1 (сильнейший из анализа кадра и онсетов файла). */
  onset: number;
  /** Ползунок реакции 0..1. */
  reaction: number;
}

export interface CollageReaction {
  /** Общая экспозиция: >0 подмешивает белый, <0 слегка притемняет. */
  exposure: number;
  /** Непрозрачность линий рамок 0..1. */
  lineAlpha: number;
  /** Множитель толщины линий рамок. */
  lineWidth: number;
  /** Сила искр на краях облаков 0..1. */
  sparkle: number;
  /** Сила глитча 0..1. */
  glitch: number;
  /** Множитель силы битовых сдвигов плиток. */
  beatGain: number;
}

/** Реакция на громкость, верхние частоты и онсет как чистая функция уровней кадра. */
export function collageReaction(input: ReactionInput): CollageReaction {
  const k = clamp01(input.reaction);
  const level = loudness(input.rms);
  return {
    exposure: k * (-0.03 + 0.28 * level),
    lineAlpha: clamp01(0.4 + 0.5 * k * level),
    lineWidth: 1 + 1.3 * k * level,
    sparkle: k * loudness(input.highs, 4.5),
    glitch: k * clamp01(input.onset),
    beatGain: k * (0.65 + 0.35 * level),
  };
}
