// API модов v2 для нативного LoopViz. Выполняется в QuickJS до загрузки модов.
// Мод: `export default defineMod({ slot, params, shader?, update?, draw? })`.
// Шейдерный мод отдаёт GLSL-фрагмент и объявление uniform, `update` каждый кадр возвращает их значения.
// 2D-мод рисует через `draw(frame, params, g, size)`: вызовы `g` копят список команд, Rust растеризует его разом.

globalThis.defineMod = (def) => def;

const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));
const lerp = (a, b, k) => a + (b - a) * k;
const smoothstep = (e0, e1, x) => {
  const t = clamp((x - e0) / (e1 - e0), 0, 1);
  return t * t * (3 - 2 * t);
};

/**
 * Путь как плоский массив чисел: код операции (1 M, 2 L, 3 arcTo, 4 roundRect, 5 arc, 6 quad, 7 close) и аргументы.
 * При рисовании числа копируются в общий Float64Array кадра; Rust читает его как срез памяти, без JSON.
 */
class Path {
  constructor() {
    this.ops = [];
  }
  moveTo(x, y) {
    this.ops.push(1, x, y);
    return this;
  }
  lineTo(x, y) {
    this.ops.push(2, x, y);
    return this;
  }
  /** Как CanvasRenderingContext2D.arcTo. */
  arcTo(x1, y1, x2, y2, r) {
    this.ops.push(3, x1, y1, x2, y2, r);
    return this;
  }
  /** Как CanvasRenderingContext2D.roundRect с одним радиусом. */
  roundRect(x, y, w, h, r) {
    this.ops.push(4, x, y, w, h, r);
    return this;
  }
  rect(x, y, w, h) {
    this.ops.push(4, x, y, w, h, 0);
    return this;
  }
  /** Как CanvasRenderingContext2D.arc: углы в радианах, ccw — против часовой. */
  arc(x, y, r, a0, a1, ccw = false) {
    this.ops.push(5, x, y, r, a0, a1, ccw ? 1 : 0);
    return this;
  }
  circle(x, y, r) {
    return this.moveTo(x + r, y).arc(x, y, r, 0, Math.PI * 2);
  }
  quadTo(cx, cy, x, y) {
    this.ops.push(6, cx, cy, x, y);
    return this;
  }
  close() {
    this.ops.push(7);
    return this;
  }
}

/**
 * Рисование без состояния: всё нужное передаётся аргументом `style`.
 * style: color [r,g,b] линейный, alpha 0..1 (как альфа цвета в CSS), opacity 0..1 (как globalAlpha),
 * gradient { type: "linear" | "radial", x0, y0, x1, y1 | x, y, r, stops: [[offset, [r,g,b], alpha], ...] },
 * width, cap ("butt" | "round" | "square"), join ("miter" | "round" | "bevel") для обводки,
 * shadow { color, alpha, blur } (тень заливки, свечение обводки),
 * font, size, align ("left" | "center" | "right"), baseline ("middle" | "alphabetic" | "top").
 */
let nums = new Float64Array(1 << 16);
let numLen = 0;

/** Копирует числа пути в общий буфер кадра и возвращает [смещение, длина]. */
function storePath(ops) {
  if (numLen + ops.length > nums.length) {
    let size = nums.length;
    while (numLen + ops.length > size) size *= 2;
    const next = new Float64Array(size);
    next.set(nums.subarray(0, numLen));
    nums = next;
  }
  const at = numLen;
  for (let i = 0; i < ops.length; i++) nums[numLen++] = ops[i];
  return [at, ops.length];
}

class Painter {
  constructor() {
    this.list = [];
  }
  fill(path, style) {
    this.list.push({ op: "fill", path: storePath(path.ops), ...style });
  }
  stroke(path, style) {
    this.list.push({ op: "stroke", path: storePath(path.ops), ...style });
  }
  rect(x, y, w, h, style) {
    this.fill(new Path().rect(x, y, w, h), style);
  }
  roundRect(x, y, w, h, r, style) {
    this.fill(new Path().roundRect(x, y, w, h, r), style);
  }
  line(x0, y0, x1, y1, style) {
    this.stroke(new Path().moveTo(x0, y0).lineTo(x1, y1), style);
  }
  /** Стирает прямоугольник линейным градиентом прозрачности от `from` в точке 0 до `to` в точке 1. */
  erase(x, y, w, h, gradient) {
    this.list.push({ op: "erase", path: storePath(new Path().rect(x, y, w, h).ops), ...gradient });
  }
  /** Всё, что нарисовано внутри fn, обрезается прямоугольником. */
  clip(x, y, w, h, fn) {
    this.list.push({ op: "push", path: storePath(new Path().rect(x, y, w, h).ops) });
    try {
      fn();
    } finally {
      this.list.push({ op: "pop" });
    }
  }
  /** Картинка из параметра вида image в прямоугольник; style.opacity — прозрачность. */
  image(src, x, y, w, h, style = {}) {
    if (src) this.list.push({ op: "image", src: String(src), x, y, w, h, opacity: style.opacity ?? 1 });
  }
  /** Размер картинки [w, h] в пикселях или null, если картинки нет. */
  imageSize(src) {
    return src ? __imageSize(String(src)) : null;
  }
  text(text, x, y, style) {
    this.list.push({ op: "text", text: String(text), x, y, ...style });
  }
  /** Ширина строки в пикселях (как measureText(...).width). */
  measure(text, style) {
    return __measure(style.font, style.size, String(text));
  }
}

const linearToSrgb = (c) => (c <= 0.0031308 ? c * 12.92 : 1.055 * c ** (1 / 2.4) - 0.055);
const srgbToLinear = (c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);

globalThis.lv = {
  clamp,
  lerp,
  smoothstep,
  linearToSrgb,
  srgbToLinear,
  path: () => new Path(),
  fonts: ["JetBrains Mono", "IBM Plex Mono", "Space Mono"],
};

const mods = {};
let frame = null;
// Неизменные за ролик части кадра (пики волны) приходят один раз, а не в каждом кадре.
let staticPart = {};

globalThis.__setStatic = (json) => {
  const s = JSON.parse(json);
  staticPart = { peaks: Float32Array.from(s.peaks ?? []) };
};

globalThis.__register = (key, def) => {
  if (!def || typeof def !== "object") throw new Error("default-экспорт мода должен быть defineMod({...})");
  if (!def.shader && typeof def.draw !== "function") throw new Error("моду нужен shader или draw");
  if (def.shader && typeof def.update !== "function") throw new Error("шейдерному моду нужен update(frame, params)");
  mods[key] = def;
  return JSON.stringify({
    slot: def.slot,
    name: def.name ?? null,
    kind: def.shader ? "shader" : "draw",
    params: def.params ?? {},
    fragment: def.shader?.fragment ?? null,
    uniforms: def.shader ? Object.entries(def.shader.uniforms ?? {}) : [],
  });
};

globalThis.__unregister = (key) => {
  delete mods[key];
};

globalThis.__setFrame = (json) => {
  frame = JSON.parse(json);
  frame.audio.bands = Float32Array.from(frame.audio.bands);
  frame.audio.spectrum = Float32Array.from(frame.audio.spectrum);
  frame.wave.peaks = staticPart.peaks ?? new Float32Array(0);
};

globalThis.__update = (key, paramsJson, w, h) => JSON.stringify(mods[key].update(frame, JSON.parse(paramsJson), { w, h }));

globalThis.__draw = (key, paramsJson, w, h) => {
  numLen = 0;
  const g = new Painter();
  mods[key].draw(frame, JSON.parse(paramsJson), g, { w, h });
  globalThis.__drawNums = nums.subarray(0, numLen);
  return JSON.stringify(g.list);
};
