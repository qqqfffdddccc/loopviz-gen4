import { describe, expect, it } from "vitest";
import {
  BAND_BINS,
  bandLevels,
  beatAmplitude,
  beatShare,
  collageBeat,
  collageReaction,
  KICK_FRACTION,
  kickEnvelope,
  loopBeatCount,
  onsetEnvelope,
  tileLevels,
} from "./collage-schedule";

describe("collageBeat", () => {
  it("замкнут на длину петли: кадр через петлю тот же", () => {
    const a = collageBeat(3.37, 2);
    const b = collageBeat(3.37 + loopBeatCount(2), 2);
    expect(b.layout).toBe(a.layout);
    expect(b.beatIdx).toBe(a.beatIdx);
    expect(b.downbeat).toBe(a.downbeat);
    expect(b.step).toBe(a.step);
    expect(b.kick).toBeCloseTo(a.kick, 9);
    expect(b.flash).toBeCloseTo(a.flash, 9);
    expect(b.pulse).toBeCloseTo(a.pulse, 9);
  });

  it("на стыке петли индексы сворачиваются в начало", () => {
    const first = collageBeat(0.02, 1);
    expect(first.beatIdx).toBe(0);
    expect(first.downbeat).toBe(true);
    expect(collageBeat(4.02, 1).beatIdx).toBe(0);
    expect(collageBeat(3.99, 1).beatIdx).toBe(3);
  });

  it("раскладка полностью меняется на первой доле каждого такта", () => {
    expect(collageBeat(0.1, 4).layout).toBe(0);
    expect(collageBeat(3.9, 4).layout).toBe(0);
    expect(collageBeat(4.0, 4).layout).toBe(1);
    expect(collageBeat(7.9, 4).layout).toBe(1);
    expect(collageBeat(8.0, 4).layout).toBe(2);
    const layouts = new Set([0, 4, 8, 12].map((b) => collageBeat(b + 0.5, 4).layout));
    expect(layouts.size).toBe(4);
  });

  it("слой раскладки замкнут в петле: номера лежат в 0..loopBars-1", () => {
    for (let beat = -9; beat < 40; beat += 0.37) {
      const { layout } = collageBeat(beat, 3);
      expect(layout).toBeGreaterThanOrEqual(0);
      expect(layout).toBeLessThan(3);
    }
  });

  it("вспышка только на первой доле такта и затухает", () => {
    expect(collageBeat(8, 4).flash).toBe(1);
    expect(collageBeat(8.4, 4).flash).toBeLessThan(collageBeat(8.05, 4).flash);
    expect(collageBeat(8.9, 4).flash).toBeLessThan(0.01);
    expect(collageBeat(9.0, 4).flash).toBe(0);
    expect(collageBeat(10.2, 4).flash).toBe(0);
  });

  it("пульс максимален на ударе и затухает", () => {
    expect(collageBeat(2, 4).pulse).toBe(1);
    expect(collageBeat(2.8, 4).pulse).toBeLessThan(collageBeat(2.1, 4).pulse);
  });

  it("шаг мерцания меняется 8 раз за долю и замкнут", () => {
    expect(collageBeat(1.0, 1).step).toBe(8);
    expect(collageBeat(1.13, 1).step).toBe(9);
    expect(collageBeat(4.0, 1).step).toBe(0);
    expect(collageBeat(3.99, 1).step).toBe(31);
  });

  it("отрицательные доли тоже сворачиваются в петлю", () => {
    const c = collageBeat(-0.5, 1);
    expect(c.beatIdx).toBe(3);
    expect(c.downbeat).toBe(false);
  });

  it("не зависит от истории вызовов", () => {
    const first = collageBeat(6.4, 4);
    collageBeat(100, 4);
    expect(collageBeat(6.4, 4)).toEqual(first);
  });
});

describe("kickEnvelope", () => {
  it("максимум на ударе, плавный спад к нулю за KICK_FRACTION доли", () => {
    expect(kickEnvelope(0)).toBe(1);
    expect(kickEnvelope(KICK_FRACTION)).toBe(0);
    expect(kickEnvelope(0.9)).toBe(0);
    expect(kickEnvelope(KICK_FRACTION / 2)).toBeLessThan(0.2);
    expect(kickEnvelope(0.02)).toBeGreaterThan(0.75);
  });

  it("монотонно убывает", () => {
    let prev = Infinity;
    for (let f = 0; f <= KICK_FRACTION; f += 0.01) {
      const v = kickEnvelope(f);
      expect(v).toBeLessThanOrEqual(prev);
      prev = v;
    }
  });

  it("через collageBeat: сдвиг на первых 0.25 доли и покой дальше", () => {
    expect(collageBeat(5, 4).kick).toBe(1);
    expect(collageBeat(5.1, 4).kick).toBeGreaterThan(0.1);
    expect(collageBeat(5.3, 4).kick).toBe(0);
  });
});

describe("доля и амплитуда сдвигов", () => {
  it("на каждой доле двигается не меньше 40% плиток, на первой доле такта все", () => {
    expect(beatShare(0, false)).toBeGreaterThanOrEqual(0.4);
    expect(beatShare(1, false)).toBeLessThanOrEqual(1);
    expect(beatShare(0.5, true)).toBe(1);
  });

  it("первая доля такта сдвигает дальше, чем остальные", () => {
    expect(beatAmplitude(0.5, true)).toBeGreaterThan(beatAmplitude(0.5, false));
    expect(beatAmplitude(0, false)).toBeGreaterThanOrEqual(0.5);
    expect(beatAmplitude(1, true)).toBeGreaterThanOrEqual(0.8);
  });
});

describe("onsetEnvelope", () => {
  const onsets = [
    { time: 1.0, strength: 1 },
    { time: 2.0, strength: 0.5 },
    { time: 9.8, strength: 0.8 },
  ];

  it("1 на онсете и спад за ~0.15 с", () => {
    expect(onsetEnvelope(onsets, 1.0, null)).toBeCloseTo(1, 9);
    expect(onsetEnvelope(onsets, 1.15, null)).toBeCloseTo(Math.exp(-1), 6);
    expect(onsetEnvelope(onsets, 1.6, null)).toBeLessThan(0.03);
  });

  it("до первого онсета и между онсетами почти ноль", () => {
    expect(onsetEnvelope(onsets, 0.5, null)).toBe(0);
    // 0.85 с после удара: e^(-0.85/0.15) ≈ 0.0035, следующий онсет ещё не наступил.
    expect(onsetEnvelope(onsets, 1.85, null)).toBeLessThan(0.01);
  });

  it("учитывает силу онсета", () => {
    expect(onsetEnvelope(onsets, 2.0, null)).toBeCloseTo(0.5, 9);
  });

  it("онсет в конце фрагмента доживает после стыка петли", () => {
    const span = { start: 0, end: 10 };
    const afterSeam = onsetEnvelope(onsets, 0.05, span);
    expect(afterSeam).toBeCloseTo(0.8 * Math.exp(-0.25 / 0.15), 6);
    expect(onsetEnvelope(onsets, 0.05, null)).toBe(0);
  });

  it("не зависит от истории вызовов", () => {
    const first = onsetEnvelope(onsets, 1.08, null);
    onsetEnvelope(onsets, 9.9, { start: 0, end: 10 });
    expect(onsetEnvelope(onsets, 1.08, null)).toBe(first);
  });
});

describe("bandLevels", () => {
  it("тишина даёт нули, громкий спектр даёт заметные уровни", () => {
    const quiet = bandLevels(new Float32Array(64), new Float32Array(BAND_BINS));
    const loud = bandLevels(new Float32Array(64).fill(0.5), new Float32Array(BAND_BINS));
    expect(Math.max(...quiet)).toBe(0);
    expect(Math.min(...loud)).toBeGreaterThan(0.7);
  });

  it("разные полосы дают разные уровни: плитки пляшут под свои частоты", () => {
    const spectrum = new Float32Array(64);
    for (let i = 0; i < 8; i++) spectrum[i] = 0.9;
    const out = bandLevels(spectrum, new Float32Array(BAND_BINS));
    expect(out[0]).toBeGreaterThan(0.8);
    expect(out[BAND_BINS - 1]).toBe(0);
  });

  it("работает и с 8 полосами, и с пустым источником", () => {
    const out = bandLevels(new Float32Array(8).fill(0.3), new Float32Array(BAND_BINS));
    expect(out.every((v) => v > 0.4)).toBe(true);
    expect(Array.from(bandLevels([], new Float32Array(BAND_BINS))).every((v) => v === 0)).toBe(true);
  });

  it("верхние полосы усилены наклоном при равном входе", () => {
    const out = bandLevels(new Float32Array(64).fill(0.2), new Float32Array(BAND_BINS));
    expect(out[BAND_BINS - 1] ?? 0).toBeGreaterThan(out[0] ?? 1);
  });
});

describe("collageReaction", () => {
  const quiet = collageReaction({ rms: 0.02, highs: 0.02, onset: 0, reaction: 0.8 });
  const loud = collageReaction({ rms: 0.6, highs: 0.5, onset: 1, reaction: 0.8 });

  it("громкий кадр с онсетом сильно отличается от тихого по каждому каналу", () => {
    expect(loud.exposure - quiet.exposure).toBeGreaterThan(0.12);
    expect(loud.lineAlpha - quiet.lineAlpha).toBeGreaterThan(0.25);
    expect(loud.lineWidth - quiet.lineWidth).toBeGreaterThan(0.6);
    expect(loud.sparkle - quiet.sparkle).toBeGreaterThan(0.4);
    expect(loud.glitch - quiet.glitch).toBeGreaterThan(0.7);
    expect(loud.beatGain / quiet.beatGain).toBeGreaterThan(1.3);
  });

  it("тихий кадр почти не глитчит и не искрит", () => {
    expect(quiet.glitch).toBe(0);
    expect(quiet.sparkle).toBeLessThan(0.1);
    expect(Math.abs(quiet.exposure)).toBeLessThan(0.03);
  });

  it("реакция 0 гасит всё, кроме базовой линии", () => {
    const off = collageReaction({ rms: 1, highs: 1, onset: 1, reaction: 0 });
    expect(off.exposure).toBeCloseTo(0, 9);
    expect(off.glitch).toBe(0);
    expect(off.sparkle).toBe(0);
    expect(off.beatGain).toBe(0);
    expect(off.lineWidth).toBe(1);
  });

  it("слайдер масштабирует отклик монотонно", () => {
    const half = collageReaction({ rms: 0.6, highs: 0.5, onset: 1, reaction: 0.4 });
    expect(half.glitch).toBeLessThan(loud.glitch);
    expect(half.exposure).toBeLessThan(loud.exposure);
    expect(half.beatGain).toBeLessThan(loud.beatGain);
  });

  it("устойчив к мусорным значениям", () => {
    const bad = collageReaction({ rms: Number.NaN, highs: -3, onset: Number.POSITIVE_INFINITY, reaction: 2 });
    for (const v of Object.values(bad)) expect(Number.isFinite(v)).toBe(true);
  });
});

describe("tileLevels", () => {
  it("растёт с плотностью и ограничен", () => {
    expect(tileLevels(0)).toBe(2);
    expect(tileLevels(1)).toBe(6);
    expect(tileLevels(-3)).toBe(2);
    expect(tileLevels(9)).toBe(6);
    expect(tileLevels(0.5)).toBeGreaterThan(tileLevels(0.2));
  });
});
