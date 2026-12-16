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
