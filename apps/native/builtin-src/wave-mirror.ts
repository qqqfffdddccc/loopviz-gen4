// Зеркальная линия волны (порт packages/modules-builtin/src/wave/mirror.ts на API модов v2).

import { amplitudes, fragmentProgress, scaled, sliceFragmentPeaks, smoothAmplitudes } from "../../../packages/modules-builtin/src/wave/peaks";
import { unitOf, cachedPeakGain } from "./common";

export default defineMod({
  slot: "wave",
  name: "Mirror Line",
  params: {
    amplitude: { kind: "slider", label: "АМПЛИТУДА", min: 0.2, max: 1, step: 0.05, default: 0.8 },
    detail: { kind: "slider", label: "ДЕТАЛИЗАЦИЯ", min: 48, max: 480, step: 8, default: 220 },
    smooth: { kind: "slider", label: "СГЛАЖИВАНИЕ", min: 0, max: 1, step: 0.05, default: 0.6 },
    line: { kind: "slider", label: "ТОЛЩИНА ЛИНИИ", min: 1, max: 6, step: 0.25, default: 2.5 },
    fill: { kind: "slider", label: "ЗАЛИВКА ПРОЙДЕННОГО", min: 0, max: 0.6, step: 0.01, default: 0.18 },
    playhead: { kind: "toggle", label: "ПЛЕЙХЕД", default: true },
  },
  draw(frame, p, g, { w, h }) {
    const u = unitOf(frame);
    const { theme } = frame;
    const columns = Math.round(p.detail as number);
    const lineWidth = Math.max(0.75, (p.line as number) * u);
    const marginX = 32 * u;
    const mid = h / 2;
    const half = (h / 2 - 12 * u) * (p.amplitude as number);
    const span = w - marginX * 2;
    const fragment = frame.wave.fragment;
    const gain = cachedPeakGain(frame.wave.peaks);
    const values = smoothAmplitudes(scaled(amplitudes(sliceFragmentPeaks(frame.wave.peaks, fragment, columns)), gain), p.smooth as number);
    const xAt = (i: number): number => marginX + (i / (columns - 1)) * span;
    const outline = () => {
      const path = lv.path().moveTo(xAt(0), mid - (values[0] ?? 0) * half);
      for (let i = 1; i < columns; i++) path.lineTo(xAt(i), mid - (values[i] ?? 0) * half);
      for (let i = columns - 1; i >= 0; i--) path.lineTo(xAt(i), mid + (values[i] ?? 0) * half);
      return path.close();
    };

    g.line(marginX, mid, w - marginX, mid, { color: theme.ink, alpha: 0.18, width: Math.max(0.75, 1.5 * u) });
    g.stroke(outline(), { color: theme.ink, alpha: 0.5, width: lineWidth * 0.6, join: "round" });
    const playX = marginX + fragmentProgress(frame.wave.progress, fragment) * span;
    g.clip(0, 0, playX, h, () => {
      g.fill(outline(), { color: theme.accent, alpha: p.fill as number });
      g.stroke(outline(), { color: theme.accent, alpha: 0.95, width: lineWidth, join: "round" });
    });
    if (p.playhead) {
      g.line(playX, mid - half - 10 * u, playX, mid + half + 10 * u, { color: theme.ink, alpha: 0.6, width: Math.max(0.75, 1.5 * u) });
    }
  },
});
