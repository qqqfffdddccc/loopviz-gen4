// Собрано build.ts из builtin-src/overlay-text.ts. Не править вручную.
// ../../../packages/modules-builtin/src/overlay/layout.ts
var OVERLAY_POSITIONS = ["ЛЕВО ВЕРХ", "ПРАВО ВЕРХ", "ЛЕВО НИЗ", "ПРАВО НИЗ", "ЦЕНТР"];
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
    case "ЦЕНТР":
      return { x: frame.w / 2, y: (frame.h - block.h) / 2, align: "center" };
    default: {
      const unreachable = position;
      throw new Error(`Unknown position: ${String(unreachable)}`);
    }
  }
}
function lineLeft(x, width, align) {
  switch (align) {
    case "left":
      return x;
    case "right":
      return x - width;
    case "center":
      return x - width / 2;
    default: {
      const unreachable = align;
      throw new Error(`Unknown align: ${String(unreachable)}`);
    }
  }
}
function formatBpm(manual, auto) {
  const trimmed = manual.trim();
  if (trimmed)
    return trimmed;
  const rounded = Math.round(auto * 10) / 10;
  return Number.isInteger(rounded) ? String(rounded) : rounded.toFixed(1);
}
function metaLine(bpm, key) {
  return [bpm ? `${bpm} BPM` : "", key.trim()].filter(Boolean).join("  /  ");
}

// common.ts
function unitOf(frame) {
  return frame.size.h / 1920;
}

// overlay-text.ts
var MARGIN = 64;
var LINE_GAP = 0.9;
function buildLines(p, bpm, px) {
  const shape = (text) => p.uppercase ? text.toUpperCase() : text;
  return [
    { text: shape(p.title), px, alpha: 1 },
    { text: shape(p.artist), px: px * 0.82, alpha: 0.7 },
    { text: shape(metaLine(bpm, p.key)), px: px * 0.82, alpha: 0.55 }
  ].filter((line) => line.text.length > 0);
}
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
var overlay_text_default = defineMod({
  slot: "overlay",
  name: "Text Layer",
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
    position: { kind: "select", label: "ПОЛОЖЕНИЕ", options: OVERLAY_POSITIONS, default: "ЛЕВО ВЕРХ" },
    opacity: { kind: "slider", label: "ПРОЗРАЧНОСТЬ", min: 0, max: 1, step: 0.01, default: 0.85 },
    uppercase: { kind: "toggle", label: "ЗАГЛАВНЫЕ", default: true }
  },
  draw(frame, p, g, { w, h }) {
    if (!p.enabled)
      return;
    const u = unitOf(frame);
    const px = Math.max(6, Math.round(p.size * u));
    const lines = buildLines(p, formatBpm(p.bpm, frame.bpm), px);
    const gap = px * LINE_GAP;
    const logo = g.imageSize(p.logo);
    const logoH = logo ? px * 2.6 : 0;
    const logoW = logo ? logo[0] / logo[1] * logoH : 0;
    const blockH = lines.reduce((sum, line) => sum + line.px + gap, 0) - (lines.length > 0 ? gap : 0) + (logo ? logoH + gap : 0);
    const anchor = anchorFor(p.position, { w, h }, { h: blockH }, MARGIN * u);
    let y = anchor.y;
    if (logo) {
      g.image(p.logo, lineLeft(anchor.x, logoW, anchor.align), y, logoW, logoH, { opacity: p.opacity });
      y += logoH + gap;
    }
    for (const line of lines) {
      const style = { font: p.font, size: line.px, color: frame.theme.ink, alpha: line.alpha, opacity: p.opacity, baseline: "middle" };
      drawTracked(g, line.text, anchor.x, y + line.px / 2, line.px * p.tracking, anchor.align, style);
      y += line.px + gap;
    }
  }
});
export {
  overlay_text_default as default
};
