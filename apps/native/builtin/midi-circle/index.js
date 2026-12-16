// Собрано build.ts из builtin-src/midi-circle.ts. Не править вручную.
// ../../../packages/modules-builtin/src/midi/note-math.ts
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

// ../../../packages/modules-builtin/src/midi/circle-layout.ts
var PITCH_CLASS_NAMES = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
var CIRCLE_ORDERS = ["КВИНТЫ", "ХРОМАТИКА"];
function pitchClassOf(pitch) {
  return (Math.round(pitch) % 12 + 12) % 12;
}
function circleSlot(pitchClass, order) {
  return order === "КВИНТЫ" ? pitchClass * 7 % 12 : pitchClass;
}
function circleAngle(pitchClass, order) {
  return -Math.PI / 2 + circleSlot(pitchClass, order) * Math.PI * 2 / 12;
}
function circlePoint(center, radius, pitchClass, order) {
  const angle = circleAngle(pitchClass, order);
  return [center[0] + Math.cos(angle) * radius, center[1] + Math.sin(angle) * radius];
}
function collectVoices(window, t, tail, minHeat = 0.02) {
  const byClass = new Map;
  for (const note of window) {
    const heat = noteHeat(note, t, tail);
    if (heat < minHeat)
      continue;
    const pitchClass = pitchClassOf(note.pitch);
    const known = byClass.get(pitchClass);
    if (!known || heat > known.heat) {
      byClass.set(pitchClass, { pitchClass, pitch: note.pitch, velocity: note.velocity, heat });
    }
  }
  return [...byClass.values()];
}
function sortAroundCircle(voices, order) {
  return [...voices].sort((a, b) => circleSlot(a.pitchClass, order) - circleSlot(b.pitchClass, order));
}

// common.ts
function unitOf(frame) {
  return frame.size.h / 1920;
}
function mixRgb(a, b, k) {
  return [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
}

// midi-circle.ts
var LABEL_FONT = "JetBrains Mono";
var midi_circle_default = defineMod({
  slot: "midi",
  name: "Pitch Circle",
  params: {
    order: { kind: "select", label: "ПОРЯДОК", options: CIRCLE_ORDERS, default: "КВИНТЫ" },
    radius: { kind: "slider", label: "РАДИУС", min: 0.2, max: 0.46, step: 0.01, default: 0.36 },
    dotSize: { kind: "slider", label: "РАЗМЕР ТОЧЕК", min: 6, max: 40, step: 1, default: 18 },
    tail: { kind: "slider", label: "ЗАТУХАНИЕ, С", min: 0.2, max: 1.5, step: 0.05, default: 0.8 },
    spread: { kind: "slider", label: "ОКТАВЫ ПО РАДИУСУ", min: 0, max: 0.3, step: 0.01, default: 0.1 },
    connect: { kind: "toggle", label: "ЛИНИИ АККОРДА", default: true },
    labels: { kind: "toggle", label: "ПОДПИСИ", default: true }
  },
  draw(frame, p, g, { w, h }) {
    const u = unitOf(frame);
    const { theme } = frame;
    const order = p.order;
    const hairline = Math.max(0.75, 1.5 * u);
    const center = [w / 2, h / 2];
    const radius = Math.min(w, h) * p.radius;
    const [lowPitch, highPitch] = frame.midi.range;
    const midPitch = (lowPitch + highPitch) / 2;
    const halfSpan = Math.max(6, (highPitch - lowPitch) / 2);
    g.stroke(lv.path().circle(center[0], center[1], radius), { color: theme.ink, alpha: 0.16, width: hairline });
    PITCH_CLASS_NAMES.forEach((name, pitchClass) => {
      const [x, y] = circlePoint(center, radius, pitchClass, order);
      g.fill(lv.path().circle(x, y, 2.2 * u), { color: theme.ink, alpha: 0.45 });
      if (!p.labels)
        return;
      const [lx, ly] = circlePoint(center, radius + 34 * u, pitchClass, order);
      g.text(name, lx, ly, { font: LABEL_FONT, size: Math.round(15 * u), color: theme.ink, alpha: 0.6, align: "center", baseline: "middle" });
    });
    const voices = sortAroundCircle(collectVoices(frame.midi.window, frame.loopT, p.tail), order);
    const positioned = voices.map((voice) => {
      const offset = (voice.pitch - midPitch) / halfSpan * p.spread;
      const [x, y] = circlePoint(center, radius * (1 + offset), voice.pitchClass, order);
      return { voice, x, y };
    });
    if (p.connect && positioned.length > 1) {
      const closed = positioned.length > 2;
      positioned.forEach((from, i) => {
        const to = positioned[(i + 1) % positioned.length];
        if (!to || !closed && i > 0)
          return;
        const strength = Math.min(from.voice.heat, to.voice.heat);
        g.line(from.x, from.y, to.x, to.y, { color: mixRgb(theme.ink, theme.accent, 0.5 + 0.5 * strength), alpha: 0.15 + 0.7 * strength, width: hairline * (1 + strength) });
      });
    }
    for (const { voice, x, y } of positioned) {
      const size = p.dotSize * u * lv.lerp(0.55, 1, lv.clamp(voice.velocity, 0, 1)) * (0.45 + 0.55 * lv.smoothstep(0, 0.7, voice.heat));
      g.fill(lv.path().circle(x, y, size * 3.4), {
        gradient: { type: "radial", x, y, r: size * 3.4, stops: [[0, theme.accentGlow, 0.75 * voice.heat], [1, theme.accentGlow, 0]] }
      });
      g.fill(lv.path().circle(x, y, size), { color: mixRgb(theme.ink, theme.accent, lv.smoothstep(0, 0.35, voice.heat)), alpha: 0.55 + 0.45 * voice.heat });
    }
  }
});
export {
  midi_circle_default as default
};
