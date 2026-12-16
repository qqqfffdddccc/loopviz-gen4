// 2D-мод v2: скруглённые столбики по frame.audio.bands. Рисует через g без состояния.

function roundedBar(x, y, w, h, radius) {
  const r = Math.min(radius, w / 2, h / 2);
  return lv
    .path()
    .moveTo(x + r, y)
    .arcTo(x + w, y, x + w, y + h, r)
    .arcTo(x + w, y + h, x, y + h, r)
    .arcTo(x, y + h, x, y, r)
    .arcTo(x, y, x + w, y, r)
    .close();
}

export default defineMod({
  slot: "wave",
  params: {
    fill: { kind: "slider", label: "ШИРИНА СТОЛБИКА", min: 0.3, max: 0.95, step: 0.01, default: 0.62 },
    height: { kind: "slider", label: "ВЫСОТА", min: 0.2, max: 1, step: 0.01, default: 0.8 },
    round: { kind: "slider", label: "СКРУГЛЕНИЕ", min: 0, max: 1, step: 0.01, default: 1 },
    mirror: { kind: "toggle", label: "ЗЕРКАЛО", default: true },
    accent: { kind: "toggle", label: "АКЦЕНТНЫЙ ЦВЕТ", default: true },
  },
  draw(frame, params, g, { w, h }) {
    const bands = frame.audio.bands;
    const count = bands.length;
    const unit = frame.size.h / 1920;
    const margin = 32 * unit;
    const slot = (w - margin * 2) / count;
    const barWidth = slot * params.fill;
    const maxHeight = (params.mirror ? h / 2 : h) - 12 * unit;
    const baseline = params.mirror ? h / 2 : h - 6 * unit;
    const minHeight = Math.min(barWidth, 6 * unit);
    const color = params.accent ? frame.theme.accent : frame.theme.ink;

    for (let i = 0; i < count; i++) {
      const level = lv.clamp(bands[i], 0, 1) ** 0.7;
      const barHeight = Math.max(minHeight, level * maxHeight * params.height);
      const x = margin + i * slot + (slot - barWidth) / 2;
      const radius = (barWidth / 2) * params.round;
      const height = params.mirror ? barHeight * 2 : barHeight;
      g.fill(roundedBar(x, baseline - barHeight, barWidth, height, radius), { color, alpha: 0.35 + 0.6 * level });
    }
  },
});
