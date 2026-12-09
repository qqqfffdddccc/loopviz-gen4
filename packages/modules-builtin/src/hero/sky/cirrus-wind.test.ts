import { describe, expect, it } from "vitest";
import { buildWindTrack, gustShear, LAYER_COUNT, layerDrift, layerEnvelopes, seamBlend, windDrift } from "./cirrus-wind";

const DURATION = 20;
const PER_SEC = 50;

/** Пики с ударами каждые 0.5 с на тихом фоне. */
function makePeaks(): Float32Array {
  const count = DURATION * PER_SEC;
  const peaks = new Float32Array(count * 2);
  for (let i = 0; i < count; i++) {
    const phase = (i / PER_SEC) % 0.5;
    const level = 0.08 + (phase < 0.06 ? 0.7 : 0);
    peaks[2 * i] = -level;
    peaks[2 * i + 1] = level;
  }
  return peaks;
}

describe("buildWindTrack", () => {
  it("не строится по слишком короткому или беззвучному входу", () => {
    expect(buildWindTrack(new Float32Array(4), 10)).toBeNull();
    expect(buildWindTrack(makePeaks(), 0)).toBeNull();
  });

  it("детерминирован", () => {
    const a = buildWindTrack(makePeaks(), DURATION);
    const b = buildWindTrack(makePeaks(), DURATION);
    expect(a).toEqual(b);
  });
});

describe("windDrift", () => {
  const track = buildWindTrack(makePeaks(), DURATION);

  it("без трека равен времени", () => {
    expect(windDrift(null, 3.5, 1)).toBe(3.5);
    expect(windDrift(null, -2, 1)).toBe(0);
  });

  it("при нулевой реакции равен времени", () => {
    for (const t of [0, 1.3, 7.77, 19.9, 25]) {
      expect(windDrift(track, t, 0)).toBeCloseTo(t, 6);
    }
  });

  it("не убывает по времени при любой реакции", () => {
    for (const reaction of [0, 0.5, 1]) {
      let prev = -Infinity;
      for (let t = 0; t <= DURATION + 3; t += 0.013) {
        const value = windDrift(track, t, reaction);
        expect(value).toBeGreaterThanOrEqual(prev - 1e-9);
        prev = value;
      }
    }
  });

  it("не зависит от порядка вызовов", () => {
    const forward = [2, 5, 9].map((t) => windDrift(track, t, 0.7));
    const backward = [9, 5, 2].map((t) => windDrift(track, t, 0.7)).reverse();
    expect(backward).toEqual(forward);
  });
});

describe("gustShear", () => {
  const track = buildWindTrack(makePeaks(), DURATION);

  it("без трека или без порывов равен нулю", () => {
    expect(gustShear(null, 10, 0, 1)).toBe(0);
    expect(gustShear(track, 10, 0, 0)).toBe(0);
  });

  it("порывы после онсетов добавляют смещение", () => {
    expect(gustShear(track, 10, 0, 1)).toBeGreaterThan(0);
  });

  it("не убывает по времени", () => {
    let prev = -Infinity;
    for (let t = 0; t <= DURATION + 3; t += 0.013) {
      const value = gustShear(track, t, 3, 1);
      expect(value).toBeGreaterThanOrEqual(prev - 1e-9);
      prev = value;
    }
  });

  it("верхние слои сдвигаются порывами сильнее нижних", () => {
    expect(gustShear(track, 10, LAYER_COUNT - 1, 1)).toBeGreaterThan(gustShear(track, 10, 0, 1));
  });

  it("слой вне диапазона берёт ближайший крайний", () => {
    expect(gustShear(track, 10, -3, 1)).toBe(gustShear(track, 10, 0, 1));
    expect(gustShear(track, 10, 99, 1)).toBe(gustShear(track, 10, LAYER_COUNT - 1, 1));
  });
});

describe("layerEnvelopes", () => {
  const out = new Float32Array(LAYER_COUNT);

  it("при нулевой реакции все слои стоят на одном уровне", () => {
    const loud = [1, 0, 1, 0, 1, 0, 1, 0];
    const levels = [...layerEnvelopes(loud, 0, out)];
    expect(new Set(levels).size).toBe(1);
  });

  it("при полной реакции слой следует только своим полосам", () => {
    const bassOnly = [1, 0, 0, 0, 0, 0, 0, 0];
    const levels = layerEnvelopes(bassOnly, 1, out);
    expect(levels[0]).toBeCloseTo(1, 6);
    for (let layer = 1; layer < LAYER_COUNT; layer++) expect(levels[layer]).toBeCloseTo(0, 6);
  });

  it("держится в 0..1 при любом входе", () => {
    for (const reaction of [-1, 0, 0.5, 1, 2]) {
      for (const level of layerEnvelopes([5, -1, 2, 0.3, 9, 0, 1, 0.5], reaction, out)) {
        expect(level).toBeGreaterThanOrEqual(0);
        expect(level).toBeLessThanOrEqual(1);
      }
    }
  });
});

describe("layerDrift", () => {
  const track = buildWindTrack(makePeaks(), DURATION);
  const wind = { reaction: 0.7, speed: 0.1, gust: 1 };

  it("верхние слои уходят дальше нижних", () => {
    expect(layerDrift(track, 10, LAYER_COUNT - 1, wind)).toBeGreaterThan(layerDrift(track, 10, 0, wind));
  });

  it("складывается из базового ветра и порывов", () => {
    const calm = layerDrift(track, 10, 2, { ...wind, gust: 0 });
    expect(layerDrift(track, 10, 2, wind) - calm).toBeCloseTo(gustShear(track, 10, 2, 1), 9);
  });
});

describe("seamBlend", () => {
  const track = buildWindTrack(makePeaks(), DURATION);
  const start = 4;
  const end = 12;

  it("вне окна вес нулевой, у конца единичный", () => {
    expect(seamBlend(start, start, end)?.weight).toBe(0);
    expect(seamBlend(8, start, end)?.weight).toBe(0);
    expect(seamBlend(end, start, end)?.weight).toBe(1);
  });

  it("вес растёт монотонно в окне", () => {
    let prev = 0;
    for (let t = start; t <= end; t += 0.01) {
      const weight = seamBlend(t, start, end)?.weight ?? 0;
      expect(weight).toBeGreaterThanOrEqual(prev - 1e-12);
      prev = weight;
    }
  });

  it("смешанный дрейф непрерывен на стыке повтора", () => {
    const wind = { reaction: 0.6, speed: 0.1, gust: 0.6 };
    const blended = (t: number, layer: number): number => {
      const seam = seamBlend(t, start, end);
      if (!seam) return Number.NaN;
      const a = layerDrift(track, t, layer, wind);
      const b = layerDrift(track, seam.shiftedT, layer, wind);
      return a + (b - a) * seam.weight;
    };
    for (const layer of [0, LAYER_COUNT - 1]) {
      expect(blended(end, layer)).toBeCloseTo(blended(start, layer), 9);
    }
  });

  it("вырожденный фрагмент не даёт сшивки", () => {
    expect(seamBlend(5, 5, 5)).toBeNull();
    expect(seamBlend(5, 6, 4)).toBeNull();
  });
});
