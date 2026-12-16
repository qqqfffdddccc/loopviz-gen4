// Круг высот (порт packages/modules-builtin/src/midi/circle.ts на API модов v2).

import { CIRCLE_ORDERS, PITCH_CLASS_NAMES, circlePoint, collectVoices, sortAroundCircle, type CircleOrder } from "../../../packages/modules-builtin/src/midi/circle-layout";
import { mixRgb, unitOf } from "./common";

const LABEL_FONT = "JetBrains Mono";

export default defineMod({
  slot: "midi",
  name: "Pitch Circle",
  params: {
    order: { kind: "select", label: "ПОРЯДОК", options: CIRCLE_ORDERS, default: "КВИНТЫ" },
    radius: { kind: "slider", label: "РАДИУС", min: 0.2, max: 0.46, step: 0.01, default: 0.36 },
    dotSize: { kind: "slider", label: "РАЗМЕР ТОЧЕК", min: 6, max: 40, step: 1, default: 18 },
    tail: { kind: "slider", label: "ЗАТУХАНИЕ, С", min: 0.2, max: 1.5, step: 0.05, default: 0.8 },
    spread: { kind: "slider", label: "ОКТАВЫ ПО РАДИУСУ", min: 0, max: 0.3, step: 0.01, default: 0.1 },
    connect: { kind: "toggle", label: "ЛИНИИ АККОРДА", default: true },
    labels: { kind: "toggle", label: "ПОДПИСИ", default: true },
  },
  draw(frame, p, g, { w, h }) {
    const u = unitOf(frame);
    const { theme } = frame;
    const order = p.order as CircleOrder;
    const hairline = Math.max(0.75, 1.5 * u);
    const center: [number, number] = [w / 2, h / 2];
    const radius = Math.min(w, h) * (p.radius as number);
    const [lowPitch, highPitch] = frame.midi.range;
    const midPitch = (lowPitch + highPitch) / 2;
    const halfSpan = Math.max(6, (highPitch - lowPitch) / 2);

    g.stroke(lv.path().circle(center[0], center[1], radius), { color: theme.ink, alpha: 0.16, width: hairline });
    PITCH_CLASS_NAMES.forEach((name, pitchClass) => {
      const [x, y] = circlePoint(center, radius, pitchClass, order);
      g.fill(lv.path().circle(x, y, 2.2 * u), { color: theme.ink, alpha: 0.45 });
      if (!p.labels) return;
      const [lx, ly] = circlePoint(center, radius + 34 * u, pitchClass, order);
      g.text(name, lx, ly, { font: LABEL_FONT, size: Math.round(15 * u), color: theme.ink, alpha: 0.6, align: "center", baseline: "middle" });
    });

    const voices = sortAroundCircle(collectVoices(frame.midi.window, frame.loopT, p.tail as number), order);
    const positioned = voices.map((voice) => {
      const offset = ((voice.pitch - midPitch) / halfSpan) * (p.spread as number);
      const [x, y] = circlePoint(center, radius * (1 + offset), voice.pitchClass, order);
      return { voice, x, y };
    });

    if (p.connect && positioned.length > 1) {
      const closed = positioned.length > 2;
      positioned.forEach((from, i) => {
        const to = positioned[(i + 1) % positioned.length];
        if (!to || (!closed && i > 0)) return;
        const strength = Math.min(from.voice.heat, to.voice.heat);
        g.line(from.x, from.y, to.x, to.y, { color: mixRgb(theme.ink, theme.accent, 0.5 + 0.5 * strength), alpha: 0.15 + 0.7 * strength, width: hairline * (1 + strength) });
      });
    }

    for (const { voice, x, y } of positioned) {
      const size = (p.dotSize as number) * u * lv.lerp(0.55, 1, lv.clamp(voice.velocity, 0, 1)) * (0.45 + 0.55 * lv.smoothstep(0, 0.7, voice.heat));
      g.fill(lv.path().circle(x, y, size * 3.4), {
        gradient: { type: "radial", x, y, r: size * 3.4, stops: [[0, theme.accentGlow, 0.75 * voice.heat], [1, theme.accentGlow, 0]] },
      });
      g.fill(lv.path().circle(x, y, size), { color: mixRgb(theme.ink, theme.accent, lv.smoothstep(0, 0.35, voice.heat)), alpha: 0.55 + 0.45 * voice.heat });
    }
  },
});
