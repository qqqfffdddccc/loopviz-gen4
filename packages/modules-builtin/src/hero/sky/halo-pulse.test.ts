import { describe, expect, it } from "vitest";
import {
  beatPulse,
  fillShockwaves,
  haloDrive,
  haloPulse,
  highBandLevel,
  lowBandLevel,
  SHOCKWAVE_LIFE_SEC,
  shockwaveState,
} from "./halo-pulse";

describe("beatPulse", () => {
  it("на старте первой доли максимум, дальше спад", () => {
    expect(beatPulse(4)).toBeCloseTo(1, 9);
    expect(beatPulse(4.25)).toBeLessThan(beatPulse(4.1));
  });

  it("остальные доли слабее первой", () => {
    expect(beatPulse(5)).toBeLessThan(beatPulse(4));
    expect(beatPulse(5)).toBeGreaterThan(0.5);
  });

  it("сетка замкнута через такт и не зависит от истории", () => {
    expect(beatPulse(12.37)).toBeCloseTo(beatPulse(4.37), 9);
    beatPulse(99);
    expect(beatPulse(4.37)).toBe(beatPulse(4.37));
  });

  it("отрицательные и нечисловые доли не ломают результат", () => {
    expect(beatPulse(-4)).toBeCloseTo(1, 9);
    expect(beatPulse(Number.NaN)).toBe(0);
  });
});

describe("haloPulse", () => {
  it("берёт онсет, если он сильнее долей", () => {
    expect(haloPulse(0.9, 4.9)).toBeCloseTo(0.9, 9);
  });

  it("без онсетов держит приглушённую сетку долей", () => {
    expect(haloPulse(0, 4)).toBeCloseTo(0.5, 9);
  });

  it("ограничен 0..1", () => {
    expect(haloPulse(5, 4)).toBe(1);
    expect(haloPulse(-1, 4.99)).toBeGreaterThanOrEqual(0);
    expect(haloPulse(Number.NaN, 4.99)).toBeGreaterThanOrEqual(0);
  });
});

describe("highBandLevel", () => {
  it("усредняет верхние полосы", () => {
    expect(highBandLevel([1, 1, 1, 1, 1, 0.3, 0.6, 0.9])).toBeCloseTo(0.6, 9);
  });

  it("устойчив к коротким и пустым массивам", () => {
    expect(highBandLevel([])).toBe(0);
    expect(highBandLevel([0.4])).toBeCloseTo(0.4, 9);
  });
});

describe("lowBandLevel", () => {
  it("усредняет нижние полосы", () => {
    expect(lowBandLevel([0.8, 0.4, 1, 1, 1, 1, 1, 1])).toBeCloseTo(0.6, 9);
  });

  it("устойчив к пустому массиву", () => {
    expect(lowBandLevel([])).toBe(0);
  });
});

describe("haloDrive", () => {
  const quiet = { rms: 0, bands: [0, 0, 0, 0, 0, 0, 0, 0], onset: 0 };
  const kick = { rms: 0.5, bands: [1, 1, 0.2, 0.1, 0, 0, 0, 0], onset: 1 };

  it("без реакции солнце не меняется", () => {
    const drive = haloDrive(kick, 4, 0);
    expect(drive.ringScale).toBe(1);
    expect(drive.bloom).toBe(1);
    expect(drive.coreScale).toBe(1);
    expect(drive.sparkle).toBe(0);
  });

  it("на ударе бочки солнце и свечение растут", () => {
    const calm = haloDrive(quiet, 4.9, 1);
    const hit = haloDrive(kick, 4.9, 1);
    expect(hit.kick).toBe(1);
    expect(hit.coreScale).toBeGreaterThan(calm.coreScale);
    expect(hit.bloom).toBeGreaterThan(calm.bloom);
    expect(hit.ringScale).toBeCloseTo(1.06, 9);
  });

  it("множители ограничены сверху при любом входе", () => {
    const drive = haloDrive({ rms: 9, bands: [9, 9, 9, 9, 9, 9, 9, 9], onset: 9 }, 4, 5);
    expect(drive.bloom).toBeLessThanOrEqual(2.4 + 1e-9);
    expect(drive.coreScale).toBeLessThanOrEqual(2.05 + 1e-9);
    expect(drive.sparkle).toBeLessThanOrEqual(1);
  });
});

describe("shockwaveState", () => {
  it("рождается невидимой и быстро проявляется", () => {
    expect(shockwaveState(0, 1).alpha).toBe(0);
    expect(shockwaveState(0.1, 1).alpha).toBeGreaterThan(0.5);
  });

  it("растёт в радиусе и гаснет к концу жизни", () => {
    expect(shockwaveState(0.4, 1).radius).toBeGreaterThan(shockwaveState(0.1, 1).radius);
    expect(shockwaveState(0.5, 1).alpha).toBeLessThan(shockwaveState(0.1, 1).alpha);
    expect(shockwaveState(SHOCKWAVE_LIFE_SEC, 1).alpha).toBe(0);
  });

  it("слабый онсет даёт более тусклую волну, нулевой не даёт ничего", () => {
    expect(shockwaveState(0.2, 0.4).alpha).toBeLessThan(shockwaveState(0.2, 1).alpha);
    expect(shockwaveState(0.2, 0).alpha).toBe(0);
    expect(shockwaveState(-0.1, 1).alpha).toBe(0);
  });
});

describe("fillShockwaves", () => {
  it("масштабирует кольца радиусом гало и обнуляет лишние слоты", () => {
    const out = { radius: new Float32Array(3), width: new Float32Array(3), alpha: new Float32Array(3) };
    out.alpha.fill(7);
    fillShockwaves([{ age: 0.2, strength: 1 }], 0.5, 1, out);
    expect(out.radius[0]).toBeCloseTo(shockwaveState(0.2, 1).radius * 0.5, 6);
    expect(out.alpha[0]).toBeCloseTo(shockwaveState(0.2, 1).alpha, 6);
    expect([...out.alpha.slice(1)]).toEqual([0, 0]);
  });
});
