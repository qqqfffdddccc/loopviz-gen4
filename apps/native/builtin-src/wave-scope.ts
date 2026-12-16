// Осциллограф (порт packages/modules-builtin/src/wave/scope.ts на API модов v2).

import { fragmentProgress, sliceWrappedPeaks } from "../../../packages/modules-builtin/src/wave/peaks";
import { fadeEdges, unitOf, cachedPeakGain } from "./common";
import type { PathBuilder } from "./mod-api-v2";

const COLUMNS = 360;

/** Знакопеременная кривая из пар [min, max]: чётные столбцы по максимуму, нечётные по минимуму (из scope.ts). */
function scopeSamples(pairs: Float32Array, smooth: number, gain = 1): Float32Array {
  const columns = pairs.length / 2;
  const raw = new Float32Array(columns);
  for (let i = 0; i < columns; i++) raw[i] = Math.max(-1, Math.min(1, ((i % 2 === 0 ? pairs[i * 2 + 1] : pairs[i * 2]) ?? 0) * gain));
  const side = smooth / 3;
  const result = new Float32Array(columns);
  for (let i = 0; i < columns; i++) {
    const prev = raw[Math.max(0, i - 1)] ?? 0;
    const next = raw[Math.min(columns - 1, i + 1)] ?? 0;
    result[i] = (raw[i] ?? 0) * (1 - side * 2) + (prev + next) * side;
  }
  return result;
}
const TRAIL_STEP = 0.35;

function tracePath(values: Float32Array, w: number, mid: number, half: number): PathBuilder {
  const path = lv.path();
  const last = values.length - 1;
  path.moveTo(0, mid - (values[0] ?? 0) * half);
  for (let i = 1; i <= last; i++) {
    const x = (i / last) * w;
    const prevX = ((i - 1) / last) * w;
    const mx = (x + prevX) / 2;
    const my = mid - (((values[i] ?? 0) + (values[i - 1] ?? 0)) / 2) * half;
    path.quadTo(prevX, mid - (values[i - 1] ?? 0) * half, mx, my);
  }
  return path;
}

export default defineMod({
  slot: "wave",
  name: "Scope",
  params: {
    window: { kind: "slider", label: "ОКНО, ДОЛЯ ФРАГМЕНТА", min: 0.04, max: 0.6, step: 0.01, default: 0.2 },
    amplitude: { kind: "slider", label: "АМПЛИТУДА", min: 0.2, max: 1, step: 0.05, default: 0.75 },
    line: { kind: "slider", label: "ТОЛЩИНА ЛИНИИ", min: 1, max: 8, step: 0.25, default: 3 },
    glow: { kind: "slider", label: "СВЕЧЕНИЕ", min: 0, max: 1, step: 0.05, default: 0.7 },
    trail: { kind: "slider", label: "ШЛЕЙФ, КОПИЙ", min: 0, max: 8, step: 1, default: 4 },
    smooth: { kind: "slider", label: "СГЛАЖИВАНИЕ", min: 0, max: 1, step: 0.05, default: 0.5 },
  },
  draw(frame, p, g, { w, h }) {
    const u = unitOf(frame);
    const { theme } = frame;
    const mid = h / 2;
    const half = (h / 2 - 12 * u) * (p.amplitude as number);
    const lineWidth = Math.max(0.75, (p.line as number) * u);
    const win = p.window as number;
    const center = fragmentProgress(frame.wave.progress, frame.wave.fragment);
    const gain = cachedPeakGain(frame.wave.peaks);
    const view = (offset: number): Float32Array =>
      scopeSamples(sliceWrappedPeaks(frame.wave.peaks, frame.wave.fragment, { from: center + offset - win / 2, to: center + offset + win / 2 }, COLUMNS), p.smooth as number, gain);

    g.line(0, mid, w, mid, { color: theme.ink, alpha: 0.16, width: Math.max(0.75, 1.5 * u) });
    const copies = Math.round(p.trail as number);
    for (let k = copies; k >= 1; k--) {
      g.stroke(tracePath(view(-k * win * TRAIL_STEP * 0.5), w, mid, half), {
        color: theme.ink,
        alpha: 0.22 * (1 - k / (copies + 1)) ** 2,
        width: Math.max(0.75, lineWidth * 0.4),
        cap: "round",
        join: "round",
      });
    }
    const glow = p.glow as number;
    g.stroke(tracePath(view(0), w, mid, half), {
      color: theme.accent,
      alpha: 0.95,
      width: lineWidth,
      cap: "round",
      join: "round",
      shadow: glow > 0 ? { color: theme.accentGlow, alpha: lv.clamp(glow, 0, 1), blur: 26 * u * glow } : undefined,
    });
    fadeEdges(g, { w, h }, { left: w * 0.22, right: w * 0.22 });
    g.fill(lv.path().circle(w / 2, mid, 3.2 * u), { color: theme.accent, alpha: 1 });
    g.line(w / 2, mid - half - 8 * u, w / 2, mid + half + 8 * u, { color: theme.ink, alpha: 0.3, width: Math.max(0.75, 1.5 * u) });
  },
});
