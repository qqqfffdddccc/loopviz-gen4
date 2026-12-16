// Общее для встроенных модулей v2: то, что в старом пакете было в define-hero.ts и common/canvas.ts.

/** Координаты пикселя в высотах зоны: центр в нуле, y вверх (как heroCoord в HERO_PRELUDE). */
export const heroCoordGlsl = /* glsl */ `
vec2 heroCoord() {
  return (vUv - vec2(0.5)) * vec2(uAspect, 1.0);
}
`;

/** Фаза движения 0..1: целое число петель по тактам, движение замыкается на стыке лупа. */
export function loopPhase(bar: number, loopBars: number): number {
  const cycles = bar / Math.max(1, Math.round(loopBars));
  return cycles - Math.floor(cycles);
}

/** Размеры модулей заданы для кадра 1080x1920: единица масштабирует их под текущую высоту. */
export function unitOf(frame: { size: { h: number } }): number {
  return frame.size.h / 1920;
}

export function mixRgb(a: readonly number[], b: readonly number[], k: number): [number, number, number] {
  return [a[0]! + (b[0]! - a[0]!) * k, a[1]! + (b[1]! - a[1]!) * k, a[2]! + (b[2]! - a[2]!) * k];
}

import type { Painter } from "./mod-api-v2";

/** Гасит края слоя градиентом прозрачности: зоны в пикселях (fadeEdges из common/canvas.ts). */
export function fadeEdges(g: Painter, size: { w: number; h: number }, edges: { left?: number; right?: number; top?: number; bottom?: number }): void {
  const { w, h } = size;
  if (edges.left) g.erase(0, 0, edges.left, h, { x0: 0, y0: 0, x1: edges.left, y1: 0, from: 1, to: 0 });
  if (edges.right) g.erase(w - edges.right, 0, edges.right, h, { x0: w, y0: 0, x1: w - edges.right, y1: 0, from: 1, to: 0 });
  if (edges.top) g.erase(0, 0, w, edges.top, { x0: 0, y0: 0, x1: 0, y1: edges.top, from: 1, to: 0 });
  if (edges.bottom) g.erase(0, h - edges.bottom, w, edges.bottom, { x0: 0, y0: h, x1: 0, y1: h - edges.bottom, from: 1, to: 0 });
}

import { peakGain } from "../../../packages/modules-builtin/src/wave/peaks";

let gainOf: { peaks: Float32Array; gain: number } | null = null;

/** Усиление волны по пикам файла: пики между кадрами те же, поэтому считается один раз на файл. */
export function cachedPeakGain(peaks: Float32Array): number {
  if (gainOf?.peaks !== peaks) gainOf = { peaks, gain: peakGain(peaks) };
  return gainOf.gain;
}
