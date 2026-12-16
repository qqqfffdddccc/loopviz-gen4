// Падающие ноты (порт packages/modules-builtin/src/midi/falling.ts на API модов v2).

import { fitPitchRange, noteHeat } from "../../../packages/modules-builtin/src/midi/note-math";
import { fadeEdges, mixRgb, unitOf } from "./common";

const BLACK_KEYS: ReadonlySet<number> = new Set([1, 3, 6, 8, 10]);

export default defineMod({
  slot: "midi",
  name: "Falling Notes",
  params: {
    lookahead: { kind: "slider", label: "ВЫСОТА ПАДЕНИЯ, С", min: 1, max: 4, step: 0.1, default: 2.5 },
    noteWidth: { kind: "slider", label: "ШИРИНА", min: 3, max: 24, step: 0.5, default: 9 },
    velocity: { kind: "slider", label: "ВЛИЯНИЕ ГРОМКОСТИ", min: 0, max: 1, step: 0.05, default: 0.7 },
    tail: { kind: "slider", label: "ХВОСТ, С", min: 0.1, max: 1.5, step: 0.05, default: 0.6 },
    padding: { kind: "slider", label: "ЗАПАС ПО ВЫСОТЕ", min: 0, max: 8, step: 1, default: 2 },
    keyboard: { kind: "toggle", label: "КЛАВИАТУРА", default: true },
  },
  draw(frame, p, g, { w, h }) {
    const u = unitOf(frame);
    const { theme } = frame;
    const t = frame.loopT;
    const hairline = Math.max(0.75, 1.5 * u);
    const [low, high] = fitPitchRange(frame.midi.range, p.padding as number);
    const marginX = 36 * u;
    const spacing = (w - marginX * 2) / (high - low + 1);
    const xOf = (pitch: number): number => marginX + (pitch - low + 0.5) * spacing;
    const landY = h - (p.keyboard ? 62 : 28) * u;
    const topY = 12 * u;
    const pxPerSec = (landY - topY) / (p.lookahead as number);
    const baseWidth = Math.min((p.noteWidth as number) * u, spacing * 0.8);

    const keyHeat = new Map<number, number>();
    const falling: { x: number; top: number; bottom: number; width: number; alpha: number; heat: number }[] = [];
    for (const note of frame.midi.window) {
      const heat = noteHeat(note, t, p.tail as number);
      if (heat > 0) keyHeat.set(note.pitch, Math.max(keyHeat.get(note.pitch) ?? 0, heat));
      const bottom = Math.min(landY, landY - (note.start - t) * pxPerSec);
      const top = landY - (note.end - t) * pxPerSec;
      if (note.end <= t || top > landY || bottom < topY) continue;
      const vel = lv.clamp(note.velocity, 0, 1);
      falling.push({
        x: xOf(note.pitch),
        top: Math.max(top, topY - 40 * u),
        bottom,
        width: baseWidth * lv.lerp(1, 0.4 + 0.6 * vel, p.velocity as number),
        alpha: lv.lerp(0.7, 0.25 + 0.75 * vel, p.velocity as number),
        heat,
      });
    }

    for (const note of falling) {
      const lit = note.heat > 0.01;
      const color = lit ? mixRgb(theme.ink, theme.accent, lv.smoothstep(0, 0.6, note.heat)) : theme.ink;
      const alpha = lit ? note.alpha + (1 - note.alpha) * note.heat : note.alpha * 0.6;
      const length = Math.max(note.width, note.bottom - note.top);
      g.roundRect(note.x - note.width / 2, note.bottom - length, note.width, length, note.width / 2, {
        color,
        alpha,
        shadow: lit ? { color: theme.accentGlow, alpha: 0.8 * note.heat, blur: 18 * u * note.heat } : undefined,
      });
    }
    fadeEdges(g, { w, h }, { top: h * 0.18 });

    g.line(marginX, landY, w - marginX, landY, { color: theme.ink, alpha: 0.22, width: hairline });
    for (const [pitch, heat] of keyHeat) {
      const x = xOf(pitch);
      const r = 46 * u;
      g.rect(x - r, landY - r, 2 * r, 2 * r, {
        gradient: { type: "radial", x, y: landY, r, stops: [[0, theme.accentGlow, 0.9 * heat], [1, theme.accentGlow, 0]] },
      });
      g.line(x - spacing * 0.4, landY, x + spacing * 0.4, landY, { color: theme.accent, alpha: heat, width: hairline * 2 });
    }

    if (p.keyboard) {
      const keysY = landY + 12 * u;
      g.line(marginX, keysY, w - marginX, keysY, { color: theme.ink, alpha: 0.4, width: hairline });
      for (let pitch = low; pitch <= high; pitch++) {
        const black = BLACK_KEYS.has(((pitch % 12) + 12) % 12);
        const heat = keyHeat.get(pitch) ?? 0;
        const x = xOf(pitch);
        const len = (black ? 12 : 24) * u;
        const lit = heat > 0.01;
        g.line(x, keysY, x, keysY + len, {
          color: lit ? mixRgb(theme.ink, theme.accent, lv.smoothstep(0, 0.6, heat)) : theme.ink,
          alpha: lit ? 0.4 + 0.6 * heat : 0.4,
          width: hairline * (1 + heat),
        });
      }
    }
  },
});
