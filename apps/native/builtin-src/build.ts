// Сборка встроенных модулей v2: bun build.ts (из apps/native/builtin-src).
// Каждый модуль собирается в один ES-модуль builtin/<dir>/index.js, рядом пишется manifest.json.
// Hero-модули собираются из исходных файлов packages/modules-builtin: define-hero.ts и three подменяются адаптерами (shim/).
// id и имена берутся из метаданных исходных модулей, поэтому они совпадают с Tauri-версией.

import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const HERE = import.meta.dir;
const PKG = join(HERE, "../../../packages/modules-builtin/src");
const OUT = join(HERE, "../builtin");
const GEN = join(HERE, ".gen");

interface Entry {
  dir: string;
  /** Исходный модуль: файл и имя экспорта (метаданные и, для hero, сам код). */
  source: string;
  exportName: string;
  /** Для 2D-модулей: файл v2 в builtin-src. Для hero: undefined (собирается исходник через адаптер). */
  v2?: string;
  hidden?: boolean;
  description: string;
}

const ENTRIES: Entry[] = [
  { dir: "sky-collage", source: "hero/sky/collage.ts", exportName: "heroSkyCollage", description: "Коллаж облаков, вспыхивающих на ударах" },
  { dir: "sky-halo", source: "hero/sky/halo.ts", exportName: "skyHalo", description: "Солнце с гало, паргелиями и ударными волнами" },
  { dir: "sky-cirrus", source: "hero/sky/cirrus.ts", exportName: "heroCirrus", description: "Перистые облака, которые несёт ветер ритма" },
  { dir: "sky-nodes", source: "hero/sky/nodes.ts", exportName: "heroSkyNodes", description: "Точки слежения и рамки поверх неба" },
  { dir: "sky-planes", source: "hero/sky/planes.ts", exportName: "heroPlanes", description: "Световые плоскости в перспективе" },
  { dir: "orb", source: "hero/orb.ts", exportName: "heroOrb", hidden: true, description: "Мягкий шар (старый модуль)" },
  { dir: "fog", source: "hero/fog.ts", exportName: "heroFog", hidden: true, description: "Чернильный туман по спектру (старый модуль)" },
  { dir: "rings", source: "hero/rings.ts", exportName: "heroRings", hidden: true, description: "Кольца на ударах (старый модуль)" },
  { dir: "petals", source: "hero/petals.ts", exportName: "heroPetals", hidden: true, description: "Лепестки (старый модуль)" },
  { dir: "midi-roll", source: "midi/roll.ts", exportName: "midiRoll", v2: "midi-roll.ts", description: "Пиано-ролл с подсветкой звучащих нот" },
  { dir: "midi-falling", source: "midi/falling.ts", exportName: "midiFalling", v2: "midi-falling.ts", description: "Падающие ноты и клавиатура" },
  { dir: "midi-circle", source: "midi/circle.ts", exportName: "midiCircle", v2: "midi-circle.ts", description: "Ноты на круге квинт" },
  { dir: "wave-mirror", source: "wave/mirror.ts", exportName: "waveMirror", v2: "wave-mirror.ts", description: "Зеркальная линия волны фрагмента" },
  { dir: "wave-dots", source: "wave/dots.ts", exportName: "waveDots", v2: "wave-dots.ts", description: "Столбики из точек с пульсом у плейхеда" },
  { dir: "wave-scope", source: "wave/scope.ts", exportName: "waveScope", v2: "wave-scope.ts", description: "Осциллограф со шлейфом и свечением" },
  { dir: "overlay-text", source: "overlay/text.ts", exportName: "overlayText", v2: "overlay-text.ts", description: "Название, артист и темп поверх кадра" },
];

const shims: Bun.BunPlugin = {
  name: "loopviz-v2-shims",
  setup(build) {
    build.onResolve({ filter: /(^|\/)define-hero$/ }, () => ({ path: join(HERE, "shim/define-hero.ts") }));
    build.onResolve({ filter: /^three$/ }, () => ({ path: join(HERE, "shim/three.ts") }));
  },
};

rmSync(GEN, { recursive: true, force: true });
mkdirSync(GEN, { recursive: true });
const list: string[] = [];
for (const e of ENTRIES) {
  const original = (await import(join(PKG, e.source)))[e.exportName] as { id: string; name: string; slot: string };
  let entry = e.v2 ? join(HERE, e.v2) : join(GEN, `${e.dir}.ts`);
  if (!e.v2) writeFileSync(entry, `import { ${e.exportName} } from ${JSON.stringify(join(PKG, e.source))};\nexport default ${e.exportName};\n`);
  const result = await Bun.build({ entrypoints: [entry], format: "esm", target: "browser", plugins: [shims] });
  if (!result.success) {
    for (const log of result.logs) console.error(log);
    throw new Error(`сборка ${e.dir} не удалась`);
  }
  const code = await result.outputs[0]!.text();
  if (code.includes("three.module") || code.includes("WebGLRenderer")) throw new Error(`${e.dir}: в сборку попал three`);
  const dir = join(OUT, e.dir);
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "index.js"), `// Собрано build.ts из ${e.v2 ? `builtin-src/${e.v2}` : `packages/modules-builtin/src/${e.source}`}. Не править вручную.\n${code}`);
  const manifest = { id: original.id, name: original.name, version: "2.0.0", apiVersion: 2, entry: "index.js", author: "LoopViz", description: e.description, ...(e.hidden ? { hidden: true } : {}) };
  writeFileSync(join(dir, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
  list.push(JSON.stringify(e.dir));
  console.log(`builtin/${e.dir}: ${original.id} (${(code.length / 1024).toFixed(1)} КБ)`);
}
writeFileSync(join(HERE, "../crates/mods/src/builtin_list.rs"), `// Сгенерировано builtin-src/build.ts.\nbuiltins!(${list.join(", ")});\n`);
