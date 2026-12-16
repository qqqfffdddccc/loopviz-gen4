// Собрано build.ts из builtin-src/midi-falling.ts. Не править вручную.
// ../../../packages/modules-builtin/src/midi/note-math.ts
var MIN_PITCH_ROWS = 12;
function fitPitchRange(range, padding, minRows = MIN_PITCH_ROWS) {
  const pad = Math.max(0, Math.round(padding));
  let low = Math.min(range[0], range[1]) - pad;
  let high = Math.max(range[0], range[1]) + pad;
  const missing = minRows - (high - low + 1);
  if (missing > 0) {
    low -= Math.floor(missing / 2);
    high += Math.ceil(missing / 2);
  }
  return [low, high];
}
function fadeOut(elapsed, duration) {
  if (duration <= 0)
    return 0;
  const x = Math.min(1, Math.max(0, elapsed / duration));
  return (1 - x) * (1 - x);
}
var SUSTAIN_HEAT = 0.55;
function noteHeat(note, t, tail) {
  const age = t - note.start;
  if (age < 0)
    return 0;
  const flash = tail * 0.6;
  if (t < note.end)
    return SUSTAIN_HEAT + (1 - SUSTAIN_HEAT) * fadeOut(age, flash);
  const held = SUSTAIN_HEAT + (1 - SUSTAIN_HEAT) * fadeOut(note.end - note.start, flash);
  return held * fadeOut(t - note.end, tail);
}

// common.ts
function unitOf(frame) {
  return frame.size.h / 1920;
}
function mixRgb(a, b, k) {
  return [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
}
function fadeEdges(g, size, edges) {
  const { w, h } = size;
  if (edges.left)
    g.erase(0, 0, edges.left, h, { x0: 0, y0: 0, x1: edges.left, y1: 0, from: 1, to: 0 });
  if (edges.right)
    g.erase(w - edges.right, 0, edges.right, h, { x0: w, y0: 0, x1: w - edges.right, y1: 0, from: 1, to: 0 });
  if (edges.top)
    g.erase(0, 0, w, edges.top, { x0: 0, y0: 0, x1: 0, y1: edges.top, from: 1, to: 0 });
  if (edges.bottom)
    g.erase(0, h - edges.bottom, w, edges.bottom, { x0: 0, y0: h, x1: 0, y1: h - edges.bottom, from: 1, to: 0 });
}

// midi-falling.ts
var BLACK_KEYS = new Set([1, 3, 6, 8, 10]);
var midi_falling_default = defineMod({
  slot: "midi",
  name: "Falling Notes",
  params: {
    lookahead: { kind: "slider", label: "ВЫСОТА ПАДЕНИЯ, С", min: 1, max: 4, step: 0.1, default: 2.5 },
    noteWidth: { kind: "slider", label: "ШИРИНА", min: 3, max: 24, step: 0.5, default: 9 },
    velocity: { kind: "slider", label: "ВЛИЯНИЕ ГРОМКОСТИ", min: 0, max: 1, step: 0.05, default: 0.7 },
    tail: { kind: "slider", label: "ХВОСТ, С", min: 0.1, max: 1.5, step: 0.05, default: 0.6 },
    padding: { kind: "slider", label: "ЗАПАС ПО ВЫСОТЕ", min: 0, max: 8, step: 1, default: 2 },
    keyboard: { kind: "toggle", label: "КЛАВИАТУРА", default: true }
  },
  draw(frame, p, g, { w, h }) {
    const u = unitOf(frame);
    const { theme } = frame;
    const t = frame.loopT;
    const hairline = Math.max(0.75, 1.5 * u);
    const [low, high] = fitPitchRange(frame.midi.range, p.padding);
    const marginX = 36 * u;
    const spacing = (w - marginX * 2) / (high - low + 1);
    const xOf = (pitch) => marginX + (pitch - low + 0.5) * spacing;
    const landY = h - (p.keyboard ? 62 : 28) * u;
    const topY = 12 * u;
    const pxPerSec = (landY - topY) / p.lookahead;
    const baseWidth = Math.min(p.noteWidth * u, spacing * 0.8);
    const keyHeat = new Map;
    const falling = [];
    for (const note of frame.midi.window) {
      const heat = noteHeat(note, t, p.tail);
      if (heat > 0)
        keyHeat.set(note.pitch, Math.max(keyHeat.get(note.pitch) ?? 0, heat));
      const bottom = Math.min(landY, landY - (note.start - t) * pxPerSec);
      const top = landY - (note.end - t) * pxPerSec;
      if (note.end <= t || top > landY || bottom < topY)
        continue;
      const vel = lv.clamp(note.velocity, 0, 1);
      falling.push({
        x: xOf(note.pitch),
        top: Math.max(top, topY - 40 * u),
        bottom,
        width: baseWidth * lv.lerp(1, 0.4 + 0.6 * vel, p.velocity),
        alpha: lv.lerp(0.7, 0.25 + 0.75 * vel, p.velocity),
        heat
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
        shadow: lit ? { color: theme.accentGlow, alpha: 0.8 * note.heat, blur: 18 * u * note.heat } : undefined
      });
    }
    fadeEdges(g, { w, h }, { top: h * 0.18 });
    g.line(marginX, landY, w - marginX, landY, { color: theme.ink, alpha: 0.22, width: hairline });
    for (const [pitch, heat] of keyHeat) {
      const x = xOf(pitch);
      const r = 46 * u;
      g.rect(x - r, landY - r, 2 * r, 2 * r, {
        gradient: { type: "radial", x, y: landY, r, stops: [[0, theme.accentGlow, 0.9 * heat], [1, theme.accentGlow, 0]] }
      });
      g.line(x - spacing * 0.4, landY, x + spacing * 0.4, landY, { color: theme.accent, alpha: heat, width: hairline * 2 });
    }
    if (p.keyboard) {
      const keysY = landY + 12 * u;
      g.line(marginX, keysY, w - marginX, keysY, { color: theme.ink, alpha: 0.4, width: hairline });
      for (let pitch = low;pitch <= high; pitch++) {
        const black = BLACK_KEYS.has((pitch % 12 + 12) % 12);
        const heat = keyHeat.get(pitch) ?? 0;
        const x = xOf(pitch);
        const len = (black ? 12 : 24) * u;
        const lit = heat > 0.01;
        g.line(x, keysY, x, keysY + len, {
          color: lit ? mixRgb(theme.ink, theme.accent, lv.smoothstep(0, 0.6, heat)) : theme.ink,
          alpha: lit ? 0.4 + 0.6 * heat : 0.4,
          width: hairline * (1 + heat)
        });
      }
    }
  }
});
export {
  midi_falling_default as default
};
