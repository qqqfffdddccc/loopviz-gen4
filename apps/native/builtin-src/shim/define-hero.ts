// Подмена packages/modules-builtin/src/hero/define-hero.ts при сборке встроенных модулей v2.
// Исходный hero-модуль (фрагмент GLSL + setup с uniforms и update) превращается в шейдерный мод v2:
// объявления uniform вырезаются из GLSL и становятся объявлением мода, значения uniforms отдаются из update.

import type { FrameInput, ParamSchema, ParamValues } from "@loopviz/mod-api";

interface HeroView {
  w: number;
  h: number;
  aspect: number;
}

interface HeroInstance {
  uniforms: Record<string, { value: unknown }>;
  update(frame: FrameInput, values: ParamValues, view: HeroView): void;
}

interface HeroSpec {
  meta: { id: string; name: string; params: ParamSchema<ParamValues> };
  fragment: string;
  setup(): HeroInstance;
}

export function floatUniform(value = 0): { value: number } {
  return { value };
}

export function loopPhase(bar: number, loopBars: number): number {
  const cycles = bar / Math.max(1, Math.round(loopBars));
  return cycles - Math.floor(cycles);
}

const HERO_COORD = /* glsl */ `
vec2 heroCoord() {
  return (vUv - vec2(0.5)) * vec2(uAspect, 1.0);
}
`;

/** Объявления `uniform type name[N];` -> { name: "type[N]" }; размеры через #define раскрываются. */
function splitUniforms(fragment: string): { types: Record<string, string>; body: string } {
  const defines = new Map<string, string>();
  for (const m of fragment.matchAll(/#define\s+(\w+)\s+([\w.]+)/g)) defines.set(m[1]!, m[2]!);
  const types: Record<string, string> = {};
  const body = fragment.replace(/^[ \t]*uniform\s+(\w+)\s+(\w+)\s*(?:\[\s*(\w+)\s*\])?\s*;[ \t]*$/gm, (_all, type: string, name: string, size?: string) => {
    types[name] = size ? `${type}[${defines.get(size) ?? size}]` : type;
    return "";
  });
  return { types, body };
}

function plain(v: unknown): number | boolean | number[] {
  if (typeof v === "number" || typeof v === "boolean") return v;
  if (ArrayBuffer.isView(v)) return Array.from(v as Float32Array);
  if (Array.isArray(v)) return v.flatMap((x) => plain(x) as number | number[]);
  if (v && typeof v === "object" && "x" in v) {
    const o = v as { x: number; y: number; z?: number; w?: number };
    return [o.x, o.y, o.z, o.w].filter((c): c is number => c !== undefined);
  }
  return 0;
}

export function defineHero(spec: HeroSpec) {
  const { types, body } = splitUniforms(spec.fragment);
  let instance: HeroInstance | null = null;
  return defineMod({
    slot: "hero",
    name: spec.meta.name,
    params: spec.meta.params,
    shader: { fragment: HERO_COORD + body, uniforms: types },
    update(frame, values, size) {
      instance ??= spec.setup();
      instance.update(frame, values, { w: size.w, h: size.h, aspect: size.w / Math.max(1, size.h) });
      const out: Record<string, number | boolean | number[]> = {};
      for (const [name, u] of Object.entries(instance.uniforms)) out[name] = plain(u.value);
      return out;
    },
  });
}
