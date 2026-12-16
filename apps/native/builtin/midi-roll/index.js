// Собрано build.ts из builtin-src/midi-roll.ts. Не править вручную.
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

// midi-roll.ts
var INK_ALPHA_MIN = 0.2;
var INK_ALPHA_VELOCITY = 0.3;
var midi_roll_default = defineMod({
  slot: "midi",
  name: "Piano Roll",
  params: {
    lookahead: { kind: "slider", label: "ОКНО, С", min: 1, max: 4, step: 0.1, default: 3 },
    playhead: { kind: "slider", label: "ПЛЕЙХЕД", min: 0.1, max: 0.5, step: 0.01, default: 0.25 },
    thickness: { kind: "slider", label: "ТОЛЩИНА", min: 2, max: 24, step: 0.5, default: 8 },
    tail: { kind: "slider", label: "ХВОСТ, С", min: 0.1, max: 1.5, step: 0.05, default: 0.7 },
    padding: { kind: "slider", label: "ЗАПАС ПО ВЫСОТЕ", min: 0, max: 8, step: 1, default: 2 },
    octaveGrid: { kind: "toggle", label: "СЕТКА ОКТАВ", default: true }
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
    const pxPerSec = w * (1 - p.playhead) / p.lookahead;
    const thick = Math.min(p.thickness * u, rowH * 0.9);
    const hairline = Math.max(0.75, 1.5 * u);
    if (p.octaveGrid) {
      for (let pitch = Math.ceil(low / 12) * 12;pitch <= high; pitch += 12) {
        const y = rowY(pitch) + rowH / 2;
        g.line(0, y, w, y, { color: theme.ink, alpha: 0.1, width: hairline });
      }
    }
    const lit = [];
    for (const note of frame.midi.window) {
      const x0 = playX + (note.start - t) * pxPerSec;
      const len = Math.max(thick, (note.end - note.start) * pxPerSec);
      if (x0 + len < 0 || x0 > w)
        continue;
      const heat = noteHeat(note, t, p.tail);
      const y = rowY(note.pitch);
      if (heat > 0.01) {
        lit.push({ x: x0, y, len, heat });
        continue;
      }
      const alpha = INK_ALPHA_MIN + INK_ALPHA_VELOCITY * lv.clamp(note.velocity, 0, 1);
      g.roundRect(x0, y - thick / 2, len, thick, thick / 2, { color: theme.ink, alpha });
    }
    for (const note of lit) {
      const color = mixRgb(theme.ink, theme.accent, lv.smoothstep(0, 0.6, note.heat));
      g.roundRect(note.x, note.y - thick / 2, note.len, thick, thick / 2, {
        color,
        alpha: INK_ALPHA_MIN + (1 - INK_ALPHA_MIN) * note.heat,
        shadow: { color: theme.accentGlow, alpha: 0.85 * note.heat, blur: 22 * u * note.heat }
      });
    }
    const left = playX * 0.7;
    const right = w * 0.2;
    if (left)
      g.erase(0, 0, left, h, { x0: 0, y0: 0, x1: left, y1: 0, from: 1, to: 0 });
    if (right)
      g.erase(w - right, 0, right, h, { x0: w, y0: 0, x1: w - right, y1: 0, from: 1, to: 0 });
    const px = Math.round(playX);
    g.line(px, margin * 0.5, px, h - margin * 0.5, { color: theme.ink, alpha: 0.5, width: hairline });
  }
});
export {
  midi_roll_default as default
};
