// Порт builtin.overlay.text (packages/modules-builtin/src/overlay/text.ts) на API v2.
// Логотип в спайке не поддержан: g.image ещё нет.

const POSITIONS = ["ЛЕВО ВЕРХ", "ПРАВО ВЕРХ", "ЛЕВО НИЗ", "ПРАВО НИЗ", "ЦЕНТР"];
const MARGIN = 64;
const LINE_GAP = 0.9;

function anchorFor(position, frame, block, margin) {
  switch (position) {
    case "ЛЕВО ВЕРХ":
      return { x: margin, y: margin, align: "left" };
    case "ПРАВО ВЕРХ":
      return { x: frame.w - margin, y: margin, align: "right" };
    case "ЛЕВО НИЗ":
      return { x: margin, y: frame.h - margin - block.h, align: "left" };
    case "ПРАВО НИЗ":
      return { x: frame.w - margin, y: frame.h - margin - block.h, align: "right" };
    default:
      return { x: frame.w / 2, y: (frame.h - block.h) / 2, align: "center" };
  }
}

function lineLeft(x, width, align) {
  return align === "left" ? x : align === "right" ? x - width : x - width / 2;
}

function formatBpm(manual, auto) {
  const trimmed = manual.trim();
  if (trimmed) return trimmed;
  const rounded = Math.round(auto * 10) / 10;
  return Number.isInteger(rounded) ? String(rounded) : rounded.toFixed(1);
}

function metaLine(bpm, key) {
  return [bpm ? `${bpm} BPM` : "", key.trim()].filter(Boolean).join("  /  ");
}

function buildLines(p, bpm, px) {
  const shape = (text) => (p.uppercase ? text.toUpperCase() : text);
  return [
    { text: shape(p.title), px, alpha: 1 },
    { text: shape(p.artist), px: px * 0.82, alpha: 0.7 },
    { text: shape(metaLine(bpm, p.key)), px: px * 0.82, alpha: 0.55 },
  ].filter((line) => line.text.length > 0);
}

// Моноширинный текст посимвольно, как в оригинале: интервал задаётся явно.
function drawTracked(g, text, x, y, tracking, align, style) {
  const chars = [...text];
  const widths = chars.map((char) => g.measure(char, style));
  const total = widths.reduce((sum, w) => sum + w, 0) + tracking * Math.max(0, chars.length - 1);
  let cursor = lineLeft(x, total, align);
  chars.forEach((char, i) => {
    g.text(char, cursor, y, style);
    cursor += widths[i] + tracking;
  });
}

export default defineMod({
  slot: "overlay",
  params: {
    enabled: { kind: "toggle", label: "ПОКАЗЫВАТЬ", default: true },
    title: { kind: "text", label: "НАЗВАНИЕ", default: "LOOP 01" },
    artist: { kind: "text", label: "АРТИСТ", default: "LOOPVIZ" },
    bpm: { kind: "text", label: "BPM (ПУСТО = АВТО)", default: "" },
    key: { kind: "text", label: "ТОНАЛЬНОСТЬ", default: "" },
    logo: { kind: "image", label: "ЛОГОТИП", default: "" },
    font: { kind: "font", label: "ШРИФТ", default: "JetBrains Mono" },
    size: { kind: "slider", label: "РАЗМЕР", min: 10, max: 48, step: 1, default: 22 },
    tracking: { kind: "slider", label: "ИНТЕРВАЛ", min: 0, max: 0.6, step: 0.01, default: 0.22 },
    position: { kind: "select", label: "ПОЛОЖЕНИЕ", options: POSITIONS, default: "ЛЕВО ВЕРХ" },
    opacity: { kind: "slider", label: "ПРОЗРАЧНОСТЬ", min: 0, max: 1, step: 0.01, default: 0.85 },
    uppercase: { kind: "toggle", label: "ЗАГЛАВНЫЕ", default: true },
  },
  draw(frame, p, g, { w, h }) {
    if (!p.enabled) return;
    const u = frame.size.h / 1920;
    const px = Math.max(6, Math.round(p.size * u));
    const lines = buildLines(p, formatBpm(p.bpm, frame.bpm), px);
    const gap = px * LINE_GAP;
    const blockH = lines.reduce((sum, line) => sum + line.px + gap, 0) - (lines.length > 0 ? gap : 0);
    const anchor = anchorFor(p.position, { w, h }, { h: blockH }, MARGIN * u);
    let y = anchor.y;
    for (const line of lines) {
      const style = { font: p.font, size: line.px, color: frame.theme.ink, alpha: line.alpha, opacity: p.opacity, baseline: "middle" };
      drawTracked(g, line.text, anchor.x, y + line.px / 2, line.px * p.tracking, anchor.align, style);
      y += line.px + gap;
    }
  },
});
