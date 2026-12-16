// Собрано build.ts из builtin-src/wave-mirror.ts. Не править вручную.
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
function sliceFragmentPeaks(peaks, fragment, columns, out = new Float32Array(columns * 2)) {
  const points = peaks.length / 2;
  const valid = fragment.end > fragment.start;
  const startPoint = (valid ? fragment.start : 0) * points;
  const span = ((valid ? fragment.end : 1) - (valid ? fragment.start : 0)) * points;
  const width = span / columns;
  for (let i = 0;i < columns; i++)
    samplePeaksInto(peaks, startPoint + (i + 0.5) * width, width, out, i);
  return out;
}
function fragmentProgress(progress, fragment) {
  const length = fragment.end - fragment.start;
  if (length <= 0)
    return Math.min(1, Math.max(0, progress));
  return Math.min(1, Math.max(0, (progress - fragment.start) / length));
}
function amplitudeAt(pairs, index) {
  return Math.max(Math.abs(pairs[index * 2] ?? 0), Math.abs(pairs[index * 2 + 1] ?? 0));
}
function smoothAmplitudes(values, amount) {
  const result = new Float32Array(values.length);
  const side = amount / 3;
  for (let i = 0;i < values.length; i++) {
    const prev = values[Math.max(0, i - 1)] ?? 0;
    const next = values[Math.min(values.length - 1, i + 1)] ?? 0;
    result[i] = (values[i] ?? 0) * (1 - side * 2) + (prev + next) * side;
  }
  return result;
}
function amplitudes(pairs) {
  const result = new Float32Array(pairs.length / 2);
  for (let i = 0;i < result.length; i++)
    result[i] = amplitudeAt(pairs, i);
  return result;
}
var MAX_GAIN = 8;
var GAIN_FLOOR = 0.02;
function peakGain(peaks) {
  let top = 0;
  for (let i = 0;i < peaks.length; i++)
    top = Math.max(top, Math.abs(peaks[i] ?? 0));
  return Math.min(MAX_GAIN, 1 / Math.max(top, GAIN_FLOOR));
}
function scaled(values, gain) {
  return values.map((value) => Math.min(1, value * gain));
}

// common.ts
function unitOf(frame) {
  return frame.size.h / 1920;
}
var gainOf = null;
function cachedPeakGain(peaks) {
  if (gainOf?.peaks !== peaks)
    gainOf = { peaks, gain: peakGain(peaks) };
  return gainOf.gain;
}

// wave-mirror.ts
var wave_mirror_default = defineMod({
  slot: "wave",
  name: "Mirror Line",
  params: {
    amplitude: { kind: "slider", label: "АМПЛИТУДА", min: 0.2, max: 1, step: 0.05, default: 0.8 },
    detail: { kind: "slider", label: "ДЕТАЛИЗАЦИЯ", min: 48, max: 480, step: 8, default: 220 },
    smooth: { kind: "slider", label: "СГЛАЖИВАНИЕ", min: 0, max: 1, step: 0.05, default: 0.6 },
    line: { kind: "slider", label: "ТОЛЩИНА ЛИНИИ", min: 1, max: 6, step: 0.25, default: 2.5 },
    fill: { kind: "slider", label: "ЗАЛИВКА ПРОЙДЕННОГО", min: 0, max: 0.6, step: 0.01, default: 0.18 },
    playhead: { kind: "toggle", label: "ПЛЕЙХЕД", default: true }
  },
  draw(frame, p, g, { w, h }) {
    const u = unitOf(frame);
    const { theme } = frame;
    const columns = Math.round(p.detail);
    const lineWidth = Math.max(0.75, p.line * u);
    const marginX = 32 * u;
    const mid = h / 2;
    const half = (h / 2 - 12 * u) * p.amplitude;
    const span = w - marginX * 2;
    const fragment = frame.wave.fragment;
    const gain = cachedPeakGain(frame.wave.peaks);
    const values = smoothAmplitudes(scaled(amplitudes(sliceFragmentPeaks(frame.wave.peaks, fragment, columns)), gain), p.smooth);
    const xAt = (i) => marginX + i / (columns - 1) * span;
    const outline = () => {
      const path = lv.path().moveTo(xAt(0), mid - (values[0] ?? 0) * half);
      for (let i = 1;i < columns; i++)
        path.lineTo(xAt(i), mid - (values[i] ?? 0) * half);
      for (let i = columns - 1;i >= 0; i--)
        path.lineTo(xAt(i), mid + (values[i] ?? 0) * half);
      return path.close();
    };
    g.line(marginX, mid, w - marginX, mid, { color: theme.ink, alpha: 0.18, width: Math.max(0.75, 1.5 * u) });
    g.stroke(outline(), { color: theme.ink, alpha: 0.5, width: lineWidth * 0.6, join: "round" });
    const playX = marginX + fragmentProgress(frame.wave.progress, fragment) * span;
    g.clip(0, 0, playX, h, () => {
      g.fill(outline(), { color: theme.accent, alpha: p.fill });
      g.stroke(outline(), { color: theme.accent, alpha: 0.95, width: lineWidth, join: "round" });
    });
    if (p.playhead) {
      g.line(playX, mid - half - 10 * u, playX, mid + half + 10 * u, { color: theme.ink, alpha: 0.6, width: Math.max(0.75, 1.5 * u) });
    }
  }
});
export {
  wave_mirror_default as default
};
