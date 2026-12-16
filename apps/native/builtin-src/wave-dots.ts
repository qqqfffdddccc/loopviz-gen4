// Столбики из точек (порт packages/modules-builtin/src/wave/dots.ts на API модов v2).

import { amplitudes, fragmentProgress, scaled, sliceFragmentPeaks, smoothAmplitudes } from "../../../packages/modules-builtin/src/wave/peaks";
import { mixRgb, unitOf, cachedPeakGain } from "./common";

const DOT_GAP = 0.9;

/** Вес пульса: 1 под плейхедом, колоколом спадает с расстоянием `zone` (доли ширины). */
function pulseWeight(distance: number, zone: number): number {
  const x = distance / Math.max(zone, 1e-3);
  return Math.exp(-x * x);
}

export default defineMod({
  slot: "wave",
  name: "Dot Bars",
  params: {
    bars: { kind: "slider", label: "СТОЛБИКОВ", min: 12, max: 96, step: 1, default: 36 },
    dotSize: { kind: "slider", label: "ТОЧКА", min: 3, max: 16, step: 0.5, default: 9 },
    amplitude: { kind: "slider", label: "АМПЛИТУДА", min: 0.2, max: 1, step: 0.05, default: 0.85 },
    pulse: { kind: "slider", label: "ПУЛЬС", min: 0, max: 1, step: 0.05, default: 0.7 },
    pulseZone: { kind: "slider", label: "ЗОНА ПУЛЬСА", min: 0.02, max: 0.3, step: 0.01, default: 0.1 },
  },
  draw(frame, p, g, { w, h }) {
    const u = unitOf(frame);
    const { theme } = frame;
    const bars = Math.round(p.bars as number);
    const radius = ((p.dotSize as number) * u) / 2;
    const step = radius * 2 * (1 + DOT_GAP * 0.35);
    const marginX = 32 * u;
    const mid = h / 2;
    const maxHalf = (h / 2 - 12 * u) * (p.amplitude as number);
    const span = w - marginX * 2;
    const fragment = frame.wave.fragment;
    const gain = cachedPeakGain(frame.wave.peaks);
    const values = smoothAmplitudes(scaled(amplitudes(sliceFragmentPeaks(frame.wave.peaks, fragment, bars)), gain), 0.3);
    const progress = fragmentProgress(frame.wave.progress, fragment);
    const level = lv.clamp(frame.audio.rms * 2.2, 0, 1);
    for (let i = 0; i < bars; i++) {
      const center = (i + 0.5) / bars;
      const weight = pulseWeight(center - progress, p.pulseZone as number) * (p.pulse as number) * level;
      const played = center <= progress;
      const x = marginX + center * span;
      const reach = Math.min(maxHalf, (values[i] ?? 0) * maxHalf * (1 + 0.45 * weight));
      const dots = Math.max(0, Math.floor(reach / step));
      const remainder = reach / step - dots;
      const color = played ? mixRgb(theme.accent, theme.accentGlow, weight * 0.5) : theme.ink;
      const alpha = played ? 0.75 + 0.25 * weight : 0.4;
      const dotRadius = radius * (1 + 0.3 * weight);
      const path = lv.path().circle(x, mid, dotRadius);
      for (let k = 1; k <= dots + 1; k++) {
        const r = k <= dots ? dotRadius : dotRadius * remainder;
        if (r < 0.2) continue;
        for (const sign of [-1, 1]) path.circle(x, mid + sign * k * step, r);
      }
      g.fill(path, { color, alpha });
    }
  },
});
