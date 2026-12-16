// Пиано-ролл (порт packages/modules-builtin/src/midi/roll.ts на API модов v2).

import { fitPitchRange, noteHeat } from "../../../packages/modules-builtin/src/midi/note-math";
import { mixRgb, unitOf } from "./common";

const INK_ALPHA_MIN = 0.2;
const INK_ALPHA_VELOCITY = 0.3;


export default defineMod({
  slot: "midi",
  name: "Piano Roll",
  params: {
    lookahead: { kind: "slider", label: "ОКНО, С", min: 1, max: 4, step: 0.1, default: 3 },
    playhead: { kind: "slider", label: "ПЛЕЙХЕД", min: 0.1, max: 0.5, step: 0.01, default: 0.25 },
    thickness: { kind: "slider", label: "ТОЛЩИНА", min: 2, max: 24, step: 0.5, default: 8 },
    tail: { kind: "slider", label: "ХВОСТ, С", min: 0.1, max: 1.5, step: 0.05, default: 0.7 },
    padding: { kind: "slider", label: "ЗАПАС ПО ВЫСОТЕ", min: 0, max: 8, step: 1, default: 2 },
    octaveGrid: { kind: "toggle", label: "СЕТКА ОКТАВ", default: true },
  },
  draw(frame, p, g, { w, h }) {
    const u = unitOf(frame);
    const { theme } = frame;
    const t = frame.loopT;
    const [low, high] = fitPitchRange(frame.midi.range, p.padding);
    const margin = 24 * u;
    const rowH = (h - margin * 2) / (high - low + 1);
    const rowY = (pitch) => h - margin - (pitch - low + 0.5) * rowH;
    const playX = w * p.playhead;
    const pxPerSec = (w * (1 - p.playhead)) / p.lookahead;
    const thick = Math.min(p.thickness * u, rowH * 0.9);
    const hairline = Math.max(0.75, 1.5 * u);

    if (p.octaveGrid) {
      for (let pitch = Math.ceil(low / 12) * 12; pitch <= high; pitch += 12) {
        const y = rowY(pitch) + rowH / 2;
        g.line(0, y, w, y, { color: theme.ink, alpha: 0.1, width: hairline });
      }
    }

    const lit = [];
    for (const note of frame.midi.window) {
      const x0 = playX + (note.start - t) * pxPerSec;
      const len = Math.max(thick, (note.end - note.start) * pxPerSec);
      if (x0 + len < 0 || x0 > w) continue;
      const heat = noteHeat(note, t, p.tail);
      const y = rowY(note.pitch);
      if (heat > 0.01) {
        lit.push({ x: x0, y, len, heat });
        continue;
      }
      const alpha = INK_ALPHA_MIN + INK_ALPHA_VELOCITY * lv.clamp(note.velocity, 0, 1);
      g.roundRect(x0, y - thick / 2, len, thick, thick / 2, { color: theme.ink, alpha });
    }

    // Горячие ноты поверх спокойных, с тенью-свечением.
    for (const note of lit) {
      const color = mixRgb(theme.ink, theme.accent, lv.smoothstep(0, 0.6, note.heat));
      g.roundRect(note.x, note.y - thick / 2, note.len, thick, thick / 2, {
        color,
        alpha: INK_ALPHA_MIN + (1 - INK_ALPHA_MIN) * note.heat,
        shadow: { color: theme.accentGlow, alpha: 0.85 * note.heat, blur: 22 * u * note.heat },
      });
    }

    // Гасим края: слева до плейхеда, справа последние 20%.
    const left = playX * 0.7;
    const right = w * 0.2;
    if (left) g.erase(0, 0, left, h, { x0: 0, y0: 0, x1: left, y1: 0, from: 1, to: 0 });
    if (right) g.erase(w - right, 0, right, h, { x0: w, y0: 0, x1: w - right, y1: 0, from: 1, to: 0 });
    const px = Math.round(playX);
    g.line(px, margin * 0.5, px, h - margin * 0.5, { color: theme.ink, alpha: 0.5, width: hairline });
  },
});
