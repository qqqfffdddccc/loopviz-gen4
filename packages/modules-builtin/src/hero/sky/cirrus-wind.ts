import { extractOnsets } from "../ring-schedule";

/** Число горизонтальных слоёв перистых полос снизу вверх: нижний следует басам, верхний верхам спектра. */
export const LAYER_COUNT = 6;

/** Какие из 8 полос аудио питают слой. Индекс слоя растёт снизу вверх, то есть от низких частот к высоким. */
export const LAYER_BANDS: readonly (readonly number[])[] = [[0], [1], [2, 3], [4], [5], [6, 7]];

/** Верхние полосы тише нижних, поэтому их огибающая усиливается, чтобы слои были одинаково живыми. */
const LAYER_GAIN: readonly number[] = [1, 1.1, 1.3, 1.6, 1.9, 2.3];
/** Уровень огибающей без реакции на звук: слои стоят «в полсилы», а не пропадают. */
const REST_LEVEL = 0.45;

/** Множители базового ветра по слоям: верхние слои (струйное течение) бегут быстрее нижних. */
const LAYER_SPEED: readonly number[] = [0.5, 0.75, 1, 1.3, 1.7, 2.2];
/** Смещение слоя за один сильнейший порыв, в высотах зоны. Разное по слоям, поэтому порыв даёт сдвиг. */
export const LAYER_GUST_DISTANCE: readonly number[] = [0.2, 0.26, 0.34, 0.44, 0.58, 0.76];
/** Время затухания порыва слоя, секунды: порыв выдыхается примерно за полсекунды. */
const LAYER_GUST_TAU: readonly number[] = [0.26, 0.24, 0.22, 0.2, 0.18, 0.16];

function layerValue(table: readonly number[], layer: number): number {
  return table[Math.min(LAYER_COUNT - 1, Math.max(0, layer))] ?? 1;
}

/**
 * Огибающие слоёв 0..1 по восьми полосам. Каждый слой берёт только свои полосы, усиливает их под свой диапазон
 * и смешивает с уровнем покоя по reaction: 0 даёт одинаковые ровные слои, 1 полностью следует музыке.
 */
export function layerEnvelopes(bands: ArrayLike<number>, reaction: number, out: Float32Array): Float32Array {
  const k = Math.min(1, Math.max(0, reaction));
  for (let layer = 0; layer < LAYER_COUNT; layer++) {
    const indices = LAYER_BANDS[layer] ?? [];
    let sum = 0;
    for (const index of indices) sum += Math.min(1, Math.max(0, bands[index] ?? 0));
    const level = indices.length > 0 ? sum / indices.length : 0;
    const driven = Math.min(1, Math.sqrt(level) * layerValue(LAYER_GAIN, layer));
    out[layer] = REST_LEVEL + k * (driven - REST_LEVEL);
  }
  return out;
}

/**
 * Дрейф перистых облаков как чистая функция времени исходника. Огибающая громкости и порывы по онсетам
 * один раз интегрируются по сетке пиков файла, затем кадр берёт значение интерполяцией: порядок вызовов не важен.
 */
export interface WindTrack {
  perSec: number;
  /** Интеграл нормированной огибающей громкости, в «секундах ветра». */
  env: Float32Array;
  /** По слою: интеграл затухающих порывов после онсетов в высотах зоны на единицу силы порыва. */
  gusts: Float32Array[];
}

const SMOOTH_SEC = 0.5;
const ENV_CEIL = 3;
const GUST_SENSITIVITY = 0.5;
const MIN_POINTS = 8;

export function buildWindTrack(peaks: Float32Array, durationSec: number): WindTrack | null {
  const count = Math.floor(peaks.length / 2);
  if (count < MIN_POINTS || !(durationSec > 0)) return null;
  const perSec = count / durationSec;
  const dt = 1 / perSec;

  const raw = new Float32Array(count);
  const prefix = new Float64Array(count + 1);
  for (let i = 0; i < count; i++) {
    raw[i] = Math.max(Math.abs(peaks[2 * i] ?? 0), Math.abs(peaks[2 * i + 1] ?? 0));
    prefix[i + 1] = (prefix[i] ?? 0) + (raw[i] ?? 0);
  }

  const half = Math.max(1, Math.round((SMOOTH_SEC * perSec) / 2));
  const smooth = new Float32Array(count);
  let total = 0;
  for (let i = 0; i < count; i++) {
    const from = Math.max(0, i - half);
    const to = Math.min(count, i + half + 1);
    smooth[i] = ((prefix[to] ?? 0) - (prefix[from] ?? 0)) / (to - from);
    total += smooth[i] ?? 0;
  }
  const mean = total / count;

  const env = new Float32Array(count);
  let acc = 0;
  for (let i = 0; i < count; i++) {
    const level = mean > 1e-4 ? Math.min(ENV_CEIL, (smooth[i] ?? 0) / mean) : 1;
    env[i] = acc;
    acc += level * dt;
  }

  const impulses = new Float32Array(count);
  for (const onset of extractOnsets(peaks, durationSec, GUST_SENSITIVITY)) {
    const index = Math.min(count - 1, Math.max(0, Math.round(onset.time * perSec)));
    impulses[index] = (impulses[index] ?? 0) + onset.strength;
  }

  const gusts: Float32Array[] = [];
  for (let layer = 0; layer < LAYER_COUNT; layer++) {
    const decay = Math.exp(-dt / layerValue(LAYER_GUST_TAU, layer));
    // Нормировка подобрана так, чтобы сумма по затухающему хвосту равнялась LAYER_GUST_DISTANCE на единицу силы.
    const kick = (layerValue(LAYER_GUST_DISTANCE, layer) * (1 - decay)) / dt;
    const gust = new Float32Array(count);
    let speed = 0;
    let shift = 0;
    for (let i = 0; i < count; i++) {
      speed = speed * decay + (impulses[i] ?? 0) * kick;
      gust[i] = shift;
      shift += speed * dt;
    }
    gusts.push(gust);
  }

  return { perSec, env, gusts };
}

function sample(curve: Float32Array, perSec: number, t: number, tailRate: number): number {
  const last = curve.length - 1;
  const x = t * perSec;
  if (x >= last) return (curve[last] ?? 0) + (t - last / perSec) * tailRate;
  const i = Math.floor(x);
  const a = curve[i] ?? 0;
  const b = curve[i + 1] ?? a;
  return a + (b - a) * (x - i);
}

/**
 * Базовое смещение ветра в секундах. reaction 0 даёт ровный дрейф t, 1 полностью следует громкости.
 * Скорость остаётся неотрицательной при reaction в 0..1, поэтому облака не откатываются назад.
 */
export function windDrift(track: WindTrack | null, sourceT: number, reaction: number): number {
  const t = Math.max(0, sourceT);
  if (!track) return t;
  const k = Math.min(1, Math.max(0, reaction));
  return t + k * (sample(track.env, track.perSec, t, 1) - t);
}

/** Сдвиг слоя от порывов в высотах зоны: сумма затухающих толчков от онсетов, умноженная на amount. */
export function gustShear(track: WindTrack | null, sourceT: number, layer: number, amount: number): number {
  if (!track) return 0;
  const curve = track.gusts[Math.min(LAYER_COUNT - 1, Math.max(0, layer))];
  if (!curve) return 0;
  return Math.max(0, amount) * sample(curve, track.perSec, Math.max(0, sourceT), 0);
}

export interface LayerWind {
  reaction: number;
  /** Скорость базового ветра среднего слоя, высот зоны в секунду. */
  speed: number;
  /** Множитель порывов. */
  gust: number;
}

/** Полное смещение слоя в высотах зоны: базовый ветер с собственной скоростью слоя плюс сдвиг порывов. */
export function layerDrift(track: WindTrack | null, sourceT: number, layer: number, wind: LayerWind): number {
  return wind.speed * layerValue(LAYER_SPEED, layer) * windDrift(track, sourceT, wind.reaction) + gustShear(track, sourceT, layer, wind.gust);
}

export interface SeamBlend {
  /** Вес второй копии поля: 0 вне окна, плавно растёт до 1 к концу фрагмента. */
  weight: number;
  /** Время исходника для второй копии: на длину фрагмента раньше текущего. */
  shiftedT: number;
}

const SEAM_SHARE = 0.2;
const SEAM_MAX_SEC = 2.5;

/**
 * Окно сшивки повтора фрагмента. Дрейф монотонен, поэтому на стыке он скачет назад на D(конец) - D(начало).
 * В конце фрагмента смешиваем поле с дрейфом D(t) и поле с дрейфом D(t - длина): на самом стыке вес второго равен 1,
 * а его дрейф D(конец - длина) = D(начало), то есть ровно то, с чего стартует следующий повтор.
 * Возвращает null, если фрагмент вырожден.
 */
export function seamBlend(sourceT: number, fragStartSec: number, fragEndSec: number): SeamBlend | null {
  const length = fragEndSec - fragStartSec;
  if (!(length > 0) || !Number.isFinite(sourceT)) return null;
  const window = Math.min(SEAM_MAX_SEC, length * SEAM_SHARE);
  const x = Math.min(1, Math.max(0, (sourceT - (fragEndSec - window)) / window));
  return { weight: x * x * (3 - 2 * x), shiftedT: sourceT - length };
}
