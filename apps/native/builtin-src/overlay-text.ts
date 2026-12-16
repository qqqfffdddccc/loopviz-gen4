// Текстовый слой (порт packages/modules-builtin/src/overlay/text.ts на API модов v2).

import { anchorFor, formatBpm, lineLeft, metaLine, OVERLAY_POSITIONS } from "../../../packages/modules-builtin/src/overlay/layout";
import { unitOf } from "./common";

const MARGIN = 64;
const LINE_GAP = 0.9;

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
    uppercase: { kind: "toggle", label: "ЗАГЛАВНЫЕ", default: true },
  },
  draw(frame, p, g, { w, h }) {
    if (!p.enabled) return;
    const u = unitOf(frame);
    const px = Math.max(6, Math.round(p.size * u));
    const lines = buildLines(p, formatBpm(p.bpm, frame.bpm), px);
    const gap = px * LINE_GAP;
    const logo = g.imageSize(p.logo);
    const logoH = logo ? px * 2.6 : 0;
    const logoW = logo ? (logo[0] / logo[1]) * logoH : 0;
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
  },
});
