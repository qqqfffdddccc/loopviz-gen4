// Собрано build.ts из builtin-src/wave-dots.ts. Не править вручную.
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
function mixRgb(a, b, k) {
  return [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
}
var gainOf = null;
function cachedPeakGain(peaks) {
  if (gainOf?.peaks !== peaks)
    gainOf = { peaks, gain: peakGain(peaks) };
  return gainOf.gain;
}

// wave-dots.ts
var DOT_GAP = 0.9;
function pulseWeight(distance, zone) {
  const x = distance / Math.max(zone, 0.001);
  return Math.exp(-x * x);
}
var wave_dots_default = defineMod({
  slot: "wave",
  name: "Dot Bars",
  params: {
    bars: { kind: "slider", label: "СТОЛБИКОВ", min: 12, max: 96, step: 1, default: 36 },
    dotSize: { kind: "slider", label: "ТОЧКА", min: 3, max: 16, step: 0.5, default: 9 },
    amplitude: { kind: "slider", label: "АМПЛИТУДА", min: 0.2, max: 1, step: 0.05, default: 0.85 },
    pulse: { kind: "slider", label: "ПУЛЬС", min: 0, max: 1, step: 0.05, default: 0.7 },
    pulseZone: { kind: "slider", label: "ЗОНА ПУЛЬСА", min: 0.02, max: 0.3, step: 0.01, default: 0.1 }
  },
  draw(frame, p, g, { w, h }) {
    const u = unitOf(frame);
    const { theme } = frame;
    const bars = Math.round(p.bars);
    const radius = p.dotSize * u / 2;
    const step = radius * 2 * (1 + DOT_GAP * 0.35);
    const marginX = 32 * u;
    const mid = h / 2;
    const maxHalf = (h / 2 - 12 * u) * p.amplitude;
    const span = w - marginX * 2;
    const fragment = frame.wave.fragment;
    const gain = cachedPeakGain(frame.wave.peaks);
    const values = smoothAmplitudes(scaled(amplitudes(sliceFragmentPeaks(frame.wave.peaks, fragment, bars)), gain), 0.3);
    const progress = fragmentProgress(frame.wave.progress, fragment);
    const level = lv.clamp(frame.audio.rms * 2.2, 0, 1);
    for (let i = 0;i < bars; i++) {
      const center = (i + 0.5) / bars;
      const weight = pulseWeight(center - progress, p.pulseZone) * p.pulse * level;
      const played = center <= progress;
      const x = marginX + center * span;
      const reach = Math.min(maxHalf, (values[i] ?? 0) * maxHalf * (1 + 0.45 * weight));
      const dots = Math.max(0, Math.floor(reach / step));
      const remainder = reach / step - dots;
      const color = played ? mixRgb(theme.accent, theme.accentGlow, weight * 0.5) : theme.ink;
      const alpha = played ? 0.75 + 0.25 * weight : 0.4;
      const dotRadius = radius * (1 + 0.3 * weight);
      const path = lv.path().circle(x, mid, dotRadius);
      for (let k = 1;k <= dots + 1; k++) {
        const r = k <= dots ? dotRadius : dotRadius * remainder;
        if (r < 0.2)
          continue;
        for (const sign of [-1, 1])
          path.circle(x, mid + sign * k * step, r);
      }
      g.fill(path, { color, alpha });
    }
  }
});
export {
  wave_dots_default as default
};
