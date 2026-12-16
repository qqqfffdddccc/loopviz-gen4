// Собрано build.ts из builtin-src/wave-scope.ts. Не править вручную.
// ../../../packages/modules-builtin/src/wave/peaks.ts
function samplePeaksInto(peaks, center, width, out, index) {
  const points = peaks.length / 2;
  if (points === 0) {
    out[index * 2] = 0;
    out[index * 2 + 1] = 0;
    return;
  }
  const half = Math.max(width, 0) / 2;
  const from = center - half;
  const to = center + half;
  if (to - from >= 1) {
    let min = 0;
    let max = 0;
    const first = Math.max(0, Math.floor(from));
    const last = Math.min(points - 1, Math.ceil(to) - 1);
    for (let i = first;i <= last; i++) {
      min = Math.min(min, peaks[i * 2] ?? 0);
      max = Math.max(max, peaks[i * 2 + 1] ?? 0);
    }
    out[index * 2] = min;
    out[index * 2 + 1] = max;
    return;
  }
  const position = Math.min(Math.max(center - 0.5, 0), points - 1);
  const i0 = Math.floor(position);
  const i1 = Math.min(i0 + 1, points - 1);
  const k = position - i0;
  const mix = (offset) => {
    const a = peaks[i0 * 2 + offset] ?? 0;
    const b = peaks[i1 * 2 + offset] ?? 0;
    return a + (b - a) * k;
  };
  out[index * 2] = mix(0);
  out[index * 2 + 1] = mix(1);
}
function fragmentProgress(progress, fragment) {
  const length = fragment.end - fragment.start;
  if (length <= 0)
    return Math.min(1, Math.max(0, progress));
  return Math.min(1, Math.max(0, (progress - fragment.start) / length));
}
function sliceWrappedPeaks(peaks, fragment, window, columns, out = new Float32Array(columns * 2)) {
  const points = peaks.length / 2;
  const valid = fragment.end > fragment.start;
  const start = valid ? fragment.start : 0;
  const length = valid ? fragment.end - fragment.start : 1;
  const width = (window.to - window.from) / columns * length * points;
  for (let i = 0;i < columns; i++) {
    const rel = window.from + (window.to - window.from) * (i + 0.5) / columns;
    const wrapped = (rel % 1 + 1) % 1;
    samplePeaksInto(peaks, (start + wrapped * length) * points, width, out, i);
  }
  return out;
}
var MAX_GAIN = 8;
var GAIN_FLOOR = 0.02;
function peakGain(peaks) {
  let top = 0;
  for (let i = 0;i < peaks.length; i++)
    top = Math.max(top, Math.abs(peaks[i] ?? 0));
  return Math.min(MAX_GAIN, 1 / Math.max(top, GAIN_FLOOR));
}

// common.ts
function unitOf(frame) {
  return frame.size.h / 1920;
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
var gainOf = null;
function cachedPeakGain(peaks) {
  if (gainOf?.peaks !== peaks)
    gainOf = { peaks, gain: peakGain(peaks) };
  return gainOf.gain;
}

// wave-scope.ts
var COLUMNS = 360;
function scopeSamples(pairs, smooth, gain = 1) {
  const columns = pairs.length / 2;
  const raw = new Float32Array(columns);
  for (let i = 0;i < columns; i++)
    raw[i] = Math.max(-1, Math.min(1, ((i % 2 === 0 ? pairs[i * 2 + 1] : pairs[i * 2]) ?? 0) * gain));
  const side = smooth / 3;
  const result = new Float32Array(columns);
  for (let i = 0;i < columns; i++) {
    const prev = raw[Math.max(0, i - 1)] ?? 0;
    const next = raw[Math.min(columns - 1, i + 1)] ?? 0;
    result[i] = (raw[i] ?? 0) * (1 - side * 2) + (prev + next) * side;
  }
  return result;
}
var TRAIL_STEP = 0.35;
function tracePath(values, w, mid, half) {
  const path = lv.path();
  const last = values.length - 1;
  path.moveTo(0, mid - (values[0] ?? 0) * half);
  for (let i = 1;i <= last; i++) {
    const x = i / last * w;
    const prevX = (i - 1) / last * w;
    const mx = (x + prevX) / 2;
    const my = mid - ((values[i] ?? 0) + (values[i - 1] ?? 0)) / 2 * half;
    path.quadTo(prevX, mid - (values[i - 1] ?? 0) * half, mx, my);
  }
  return path;
}
var wave_scope_default = defineMod({
  slot: "wave",
  name: "Scope",
  params: {
    window: { kind: "slider", label: "ОКНО, ДОЛЯ ФРАГМЕНТА", min: 0.04, max: 0.6, step: 0.01, default: 0.2 },
    amplitude: { kind: "slider", label: "АМПЛИТУДА", min: 0.2, max: 1, step: 0.05, default: 0.75 },
    line: { kind: "slider", label: "ТОЛЩИНА ЛИНИИ", min: 1, max: 8, step: 0.25, default: 3 },
    glow: { kind: "slider", label: "СВЕЧЕНИЕ", min: 0, max: 1, step: 0.05, default: 0.7 },
    trail: { kind: "slider", label: "ШЛЕЙФ, КОПИЙ", min: 0, max: 8, step: 1, default: 4 },
    smooth: { kind: "slider", label: "СГЛАЖИВАНИЕ", min: 0, max: 1, step: 0.05, default: 0.5 }
  },
  draw(frame, p, g, { w, h }) {
    const u = unitOf(frame);
    const { theme } = frame;
    const mid = h / 2;
    const half = (h / 2 - 12 * u) * p.amplitude;
    const lineWidth = Math.max(0.75, p.line * u);
    const win = p.window;
    const center = fragmentProgress(frame.wave.progress, frame.wave.fragment);
    const gain = cachedPeakGain(frame.wave.peaks);
    const view = (offset) => scopeSamples(sliceWrappedPeaks(frame.wave.peaks, frame.wave.fragment, { from: center + offset - win / 2, to: center + offset + win / 2 }, COLUMNS), p.smooth, gain);
    g.line(0, mid, w, mid, { color: theme.ink, alpha: 0.16, width: Math.max(0.75, 1.5 * u) });
    const copies = Math.round(p.trail);
    for (let k = copies;k >= 1; k--) {
      g.stroke(tracePath(view(-k * win * TRAIL_STEP * 0.5), w, mid, half), {
        color: theme.ink,
        alpha: 0.22 * (1 - k / (copies + 1)) ** 2,
        width: Math.max(0.75, lineWidth * 0.4),
        cap: "round",
        join: "round"
      });
    }
    const glow = p.glow;
    g.stroke(tracePath(view(0), w, mid, half), {
      color: theme.accent,
      alpha: 0.95,
      width: lineWidth,
      cap: "round",
      join: "round",
      shadow: glow > 0 ? { color: theme.accentGlow, alpha: lv.clamp(glow, 0, 1), blur: 26 * u * glow } : undefined
    });
    fadeEdges(g, { w, h }, { left: w * 0.22, right: w * 0.22 });
    g.fill(lv.path().circle(w / 2, mid, 3.2 * u), { color: theme.accent, alpha: 1 });
    g.line(w / 2, mid - half - 8 * u, w / 2, mid + half + 8 * u, { color: theme.ink, alpha: 0.3, width: Math.max(0.75, 1.5 * u) });
  }
});
export {
  wave_scope_default as default
};
