// Типы API модов v2 для встроенных модулей и для авторов модов.
// Типы кадра и параметров совпадают с packages/mod-api/src (FrameInput, ParamSchema, ParamValues, Rgb).
import type { FrameInput, ParamSchema, ParamValues, Rgb } from "../../../../packages/mod-api/src";

export interface Size {
  w: number;
  h: number;
}

export interface PathBuilder {
  moveTo(x: number, y: number): PathBuilder;
  lineTo(x: number, y: number): PathBuilder;
  arcTo(x1: number, y1: number, x2: number, y2: number, r: number): PathBuilder;
  roundRect(x: number, y: number, w: number, h: number, r: number): PathBuilder;
  rect(x: number, y: number, w: number, h: number): PathBuilder;
  arc(x: number, y: number, r: number, a0: number, a1: number, ccw?: boolean): PathBuilder;
  circle(x: number, y: number, r: number): PathBuilder;
  quadTo(cx: number, cy: number, x: number, y: number): PathBuilder;
  close(): PathBuilder;
}

export interface GradientStyle {
  type: "linear" | "radial";
  x0?: number;
  y0?: number;
  x1?: number;
  y1?: number;
  x?: number;
  y?: number;
  r?: number;
  /** [смещение 0..1, цвет (линейный RGB), альфа] */
  stops: [number, Rgb, number][];
}

export interface Style {
  color?: Rgb;
  gradient?: GradientStyle;
  cap?: "butt" | "round" | "square";
  join?: "miter" | "round" | "bevel";
  alpha?: number;
  opacity?: number;
  width?: number;
  shadow?: { color: Rgb; alpha?: number; blur: number };
  font?: string;
  size?: number;
  align?: "left" | "center" | "right";
  baseline?: "alphabetic" | "middle" | "top" | "bottom";
}

export interface Painter {
  fill(path: PathBuilder, style: Style): void;
  stroke(path: PathBuilder, style: Style): void;
  rect(x: number, y: number, w: number, h: number, style: Style): void;
  roundRect(x: number, y: number, w: number, h: number, r: number, style: Style): void;
  line(x0: number, y0: number, x1: number, y1: number, style: Style): void;
  erase(x: number, y: number, w: number, h: number, g: { x0: number; y0: number; x1: number; y1: number; from: number; to: number }): void;
  clip(x: number, y: number, w: number, h: number, fn: () => void): void;
  image(src: string, x: number, y: number, w: number, h: number, style?: { opacity?: number }): void;
  imageSize(src: string): [number, number] | null;
  text(text: string, x: number, y: number, style: Style): void;
  measure(text: string, style: Style): number;
}

export interface ModDefinition<P extends ParamValues = ParamValues> {
  slot: "hero" | "midi" | "wave" | "overlay";
  name?: string;
  params: ParamSchema<P>;
  shader?: { fragment: string; uniforms: Record<string, string> };
  update?(frame: FrameInput, params: P, size: Size): Record<string, number | number[] | boolean>;
  draw?(frame: FrameInput, params: P, g: Painter, size: Size): void;
}

declare global {
  function defineMod<P extends ParamValues>(def: ModDefinition<P>): ModDefinition<P>;
  const lv: {
    clamp(v: number, lo: number, hi: number): number;
    lerp(a: number, b: number, k: number): number;
    smoothstep(e0: number, e1: number, x: number): number;
    linearToSrgb(c: number): number;
    srgbToLinear(c: number): number;
    path(): PathBuilder;
    fonts: readonly string[];
  };
}
