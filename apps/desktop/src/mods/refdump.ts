// Спайк spike/iced: эталонные кадры модулей для строгого сравнения с нативным рендером.
// Включается только в dev-сборке: в Tauri переменной LOOPVIZ_REFDUMP=<папка>, в обычном браузере параметром
// ?refdump=<адрес приёмника> (файлы уходят POST-запросами). Каждый модуль рисуется отдельно,
// без compositor, на синтетических детерминированных кадрах; в папку пишутся пиксели, кадры и время render.

import { invoke } from "@tauri-apps/api/core";
import {
  FloatType,
  Mesh,
  OrthographicCamera,
  PlaneGeometry,
  Scene,
  WebGLRenderTarget,
  WebGLRenderer,
  type ShaderMaterial,
} from "three";
import { DEFAULT_THEME } from "@loopviz/engine";
import { commonHelpers, type FrameInput, type ModuleContext, type NoteEvent, type ParamValues } from "@loopviz/mod-api";
import { isTauri } from "../export/ipc";
import { registry } from "../runtime/registry";
import { loadMods } from "./loader";

const FULLSCREEN_VERTEX = /* glsl */ `
varying vec2 vUv;
void main() {
  vUv = uv;
  gl_Position = vec4(position.xy, 0.0, 1.0);
}
`;

interface Case {
  name: string;
  moduleId: string;
  w: number;
  h: number;
  frame: { w: number; h: number };
  notes: number;
  pitch: [number, number];
  /** Повторов каждого кадра для замера времени render. */
  repeat: number;
}

const CASES: Case[] = [
  { name: "glow-orb", moduleId: "mod.example-glow-orb", w: 540, h: 500, frame: { w: 540, h: 960 }, notes: 0, pitch: [48, 72], repeat: 10 },
  { name: "bars", moduleId: "mod.example-bars", w: 540, h: 220, frame: { w: 540, h: 960 }, notes: 0, pitch: [48, 72], repeat: 10 },
  { name: "overlay-text", moduleId: "builtin.overlay.text", w: 540, h: 960, frame: { w: 540, h: 960 }, notes: 0, pitch: [48, 72], repeat: 10 },
  { name: "midi-roll", moduleId: "builtin.midi.roll", w: 540, h: 400, frame: { w: 540, h: 960 }, notes: 80, pitch: [48, 72], repeat: 10 },
  { name: "midi-roll-dense", moduleId: "builtin.midi.roll", w: 1080, h: 800, frame: { w: 1080, h: 1920 }, notes: 1500, pitch: [36, 96], repeat: 10 },
];

const FRAMES = 6;
const SONG = 8;

/** Детерминированный ГПСЧ: одинаковые ноты в каждом запуске. */
function lcg(seed: number): () => number {
  let s = seed >>> 0;
  return () => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    return s / 4294967296;
  };
}

function makeNotes(count: number, [lo, hi]: [number, number]): NoteEvent[] {
  const rand = lcg(1378);
  const notes: NoteEvent[] = [];
  for (let i = 0; i < count; i++) {
    const start = rand() * SONG;
    const len = 0.08 + rand() * 0.9;
    notes.push({ pitch: lo + Math.floor(rand() * (hi - lo + 1)), velocity: 0.3 + 0.7 * rand(), start, end: start + len, track: 0 });
  }
  return notes.sort((a, b) => a.start - b.start);
}

function makeFrame(c: Case, i: number, notes: NoteEvent[]): FrameInput {
  const t = 0.25 + i * 0.37;
  const k = i / (FRAMES - 1);
  const lookbehind = 1.5;
  const lookahead = 4;
  const bands = Float32Array.from({ length: 8 }, (_, b) => 0.15 + 0.6 * Math.abs(Math.sin(1.3 * i + 0.7 * b)) * (0.6 + 0.4 * k));
  const spectrum = Float32Array.from({ length: 64 }, (_, b) => 0.5 + 0.4 * Math.sin(0.3 * b + i));
  const peaks = Float32Array.from({ length: 128 }, (_, p) => (p % 2 === 0 ? -1 : 1) * (0.2 + 0.7 * Math.abs(Math.sin(p * 0.37))));
  const window = notes.filter((n) => n.end >= t - lookbehind && n.start <= t + lookahead);
  return {
    t,
    loopT: t,
    beat: t * 2,
    bar: t / 2,
    bpm: 120,
    audio: { rms: 0.3 + 0.5 * k, onset: i % 2 === 1 ? 1 : 0.2 * k, bands, spectrum },
    midi: {
      active: window.filter((n) => n.start <= t && t < n.end),
      window,
      range: c.pitch,
      lookbehind,
      lookahead,
    },
    wave: { peaks, progress: t / SONG, fragment: { start: 0, end: 1 } },
    theme: DEFAULT_THEME,
    size: { w: c.frame.w, h: c.frame.h, dpr: 1 },
  };
}

function toJson(frame: FrameInput): unknown {
  return JSON.parse(
    JSON.stringify(frame, (_key, value: unknown) => (value instanceof Float32Array ? Array.from(value) : value)),
  );
}

/** Куда писать: Tauri-команды или HTTP-приёмник (браузер). */
let receiver: string | null = null;

async function write(name: string, bytes: Uint8Array | string): Promise<void> {
  const body = typeof bytes === "string" ? new TextEncoder().encode(bytes) : bytes;
  if (receiver) {
    await fetch(`${receiver}/write?name=${encodeURIComponent(name)}`, { method: "POST", body: new Blob([body as Uint8Array<ArrayBuffer>]) });
    return;
  }
  await invoke("refdump_write", body, { headers: { "x-name": name } });
}

const log = async (message: string): Promise<void> => {
  if (receiver) {
    await fetch(`${receiver}/log`, { method: "POST", body: message });
    return;
  }
  await invoke("refdump_log", { message });
};

const finish = async (code: number): Promise<void> => {
  if (receiver) {
    await fetch(`${receiver}/done?code=${code}`, { method: "POST" });
    return;
  }
  await invoke("refdump_exit", { code });
};

interface Target {
  ctx: ModuleContext;
  begin(): void;
  /** Пиксели после render: webgl отдаёт линейные float (строки снизу вверх), canvas2d отдаёт RGBA8 без премультипликации. */
  read(): { bytes: Uint8Array; kind: "f32" | "rgba8" };
}

function webglTarget(renderer: WebGLRenderer, w: number, h: number): Target {
  const target = new WebGLRenderTarget(w, h, { depthBuffer: false, type: FloatType });
  const scene = new Scene();
  const camera = new OrthographicCamera(-1, 1, 1, -1, 0, 1);
  const quad = new Mesh(new PlaneGeometry(2, 2));
  quad.frustumCulled = false;
  scene.add(quad);
  return {
    ctx: {
      surface: "webgl",
      renderer,
      target,
      helpers: {
        ...commonHelpers,
        fullscreenVertex: FULLSCREEN_VERTEX,
        renderFullscreenPass: (material: ShaderMaterial) => {
          quad.material = material;
          renderer.render(scene, camera);
        },
      },
    },
    begin() {
      renderer.setRenderTarget(target);
      renderer.setClearColor(0x000000, 0);
      renderer.clear();
    },
    read() {
      const pixels = new Float32Array(w * h * 4);
      renderer.readRenderTargetPixels(target, 0, 0, w, h, pixels);
      renderer.setRenderTarget(null);
      return { bytes: new Uint8Array(pixels.buffer), kind: "f32" };
    },
  };
}

function canvasTarget(w: number, h: number): Target {
  const canvas = new OffscreenCanvas(w, h);
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("нет 2D-контекста");
  return {
    ctx: { surface: "canvas2d", canvas, ctx, helpers: commonHelpers },
    begin() {
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.clearRect(0, 0, w, h);
      ctx.save();
    },
    read() {
      ctx.restore();
      return { bytes: new Uint8Array(ctx.getImageData(0, 0, w, h).data.buffer), kind: "rgba8" };
    },
  };
}

async function dumpCase(c: Case, renderer: WebGLRenderer): Promise<unknown> {
  const def = registry.get(c.moduleId);
  if (!def) throw new Error(`нет модуля ${c.moduleId}`);
  const params = Object.fromEntries(Object.entries(def.params).map(([key, spec]) => [key, spec.default])) as ParamValues;
  const module = def.create();
  const target = def.surface === "webgl" ? webglTarget(renderer, c.w, c.h) : canvasTarget(c.w, c.h);
  await module.init(target.ctx);
  module.resize(c.w, c.h);
  await module.prepare?.(params);
  const notes = makeNotes(c.notes, c.pitch);
  const frames = Array.from({ length: FRAMES }, (_, i) => makeFrame(c, i, notes));
  const files: string[] = [];
  const renderMs: number[] = [];
  for (let i = 0; i < FRAMES; i++) {
    const frame = frames[i] as FrameInput;
    // Прогрев, затем замер: render + чтение пикселей (для webgl это ещё и ожидание GPU).
    target.begin();
    module.render(frame, params);
    target.read();
    const start = performance.now();
    for (let r = 0; r < c.repeat; r++) {
      target.begin();
      module.render(frame, params);
      if (r < c.repeat - 1) target.read();
    }
    const { bytes, kind } = target.read();
    renderMs.push((performance.now() - start) / c.repeat);
    const file = `${c.name}-${i}.${kind}`;
    await write(file, bytes);
    files.push(file);
  }
  module.dispose();
  const windowNotes = frames.map((f) => f.midi.window.length);
  await log(`${c.name}: ${c.w}x${c.h}, render ${renderMs.map((ms) => ms.toFixed(2)).join(" ")} мс, нот в окне ${windowNotes.join(" ")}`);
  return {
    name: c.name,
    moduleId: c.moduleId,
    surface: def.surface,
    w: c.w,
    h: c.h,
    params,
    frames: frames.map(toJson),
    files,
    renderMs,
    flipY: def.surface === "webgl",
  };
}

/** Только dev-сборка: в Tauri с LOOPVIZ_REFDUMP, в браузере с ?refdump=<приёмник>. */
export async function maybeRunRefDump(): Promise<void> {
  if (!import.meta.env.DEV) return;
  if (isTauri()) {
    const dir = await invoke<string | null>("refdump_dir").catch(() => null);
    if (!dir) return;
  } else {
    receiver = new URLSearchParams(location.search).get("refdump");
    if (!receiver) return;
  }
  try {
    if (isTauri()) await loadMods();
    const canvas = document.createElement("canvas");
    const renderer = new WebGLRenderer({ canvas, antialias: false, alpha: true });
    await log(`WebGL: ${renderer.getContext().getParameter(renderer.getContext().VERSION)}; ${navigator.userAgent}`);
    const cases = [];
    for (const c of CASES) {
      // В браузере моды из mods/ не грузятся (нужен Tauri): остаются только встроенные модули.
      if (!registry.get(c.moduleId)) {
        await log(`${c.name}: пропущен, модуль ${c.moduleId} недоступен`);
        continue;
      }
      cases.push(await dumpCase(c, renderer));
    }
    await write("cases.json", JSON.stringify({ userAgent: navigator.userAgent, cases }, null, 1));
    renderer.dispose();
    await log("ГОТОВО");
    await finish(0);
  } catch (error) {
    await log(`ОШИБКА ${error instanceof Error ? error.message : String(error)}`);
    await finish(1);
  }
}
