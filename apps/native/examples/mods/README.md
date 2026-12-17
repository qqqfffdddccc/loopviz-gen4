# Моды LoopViz (API v2)

Мод добавляет свой визуальный модуль: анимацию, MIDI-слой, волну или текстовый слой. Мод — папка с двумя файлами:

```
my-mod/
  manifest.json
  index.js
```

Здесь три примера: `example-glow-orb` (шейдер, слот «АНИМАЦИЯ»), `example-bars` (2D, слот «ВОЛНА») и `kick-tunnel` (шейдер с параметрами всех видов). Типы API лежат в `loopviz-mod-api.d.ts`: мод можно писать на TypeScript и собрать в один JS-файл.

## Установка

В приложении: блок «МОДЫ» → «[+] ДОБАВИТЬ» → папка мода. Папка копируется в папку модов пользователя под именем из `id`, затем моды перезагружаются. После установки мод сразу выбирается в своём слое. Положить папку вручную тоже можно. Изменения в папке модов приложение замечает само (раз в секунду) и перечитывает моды; «[↻] ПЕРЕЧИТАТЬ» делает то же сразу. Папку открывает «[↗] ПАПКА»:

| Система | Папка |
| --- | --- |
| Linux | `~/.local/share/LoopViz-native/mods/` (или `$XDG_DATA_HOME/LoopViz-native/mods/`) |
| macOS | `~/Library/Application Support/LoopViz-native/mods/` |
| Windows | `%APPDATA%\LoopViz-native\mods\` |

Лимиты: `manifest.json` до 64 КБ, entry-файл до 8 МБ, мод до 256 файлов и 32 МБ, без символических ссылок. Мод, который не загрузился, показывается в блоке «МОДЫ» с причиной; остальные моды это не трогает. Ошибка при выполнении видна в трёх местах: красная вкладка слоя в инспекторе, текст ошибки в зоне на превью и карточка мода в блоке «МОДЫ».

## manifest.json

То, что нужно знать о моде без запуска его кода:

```json
{
  "id": "example-glow-orb",
  "name": "Glow Orb",
  "version": "2.0.0",
  "apiVersion": 2,
  "entry": "index.js",
  "author": "LoopViz",
  "description": "Мягкий светящийся шар"
}
```

`id` — латиница, цифры, точка, дефис, подчёркивание. Слот и параметры объявляются в коде.

## index.js

ES-модуль, `export default defineMod({...})`. Мод выполняется в QuickJS: нет DOM, сети и файлов, `defineMod` и `lv` — глобальные. Мод должен быть чистой функцией кадра и параметров (никаких `Date.now()` и `Math.random()`), тогда превью и экспорт совпадают. Переменные модуля живут, пока мод загружен: в них можно держать кеши данных.

```js
export default defineMod({
  slot: "hero",            // "hero" | "midi" | "wave" | "overlay"
  name: "Glow Orb",        // необязательно: имя берётся из манифеста
  params: { ... },         // схема параметров: по ней строится инспектор
  shader: { ... },         // шейдерный мод: GLSL и объявление uniform
  update(frame, params, size) { ... },   // для шейдерного мода: значения uniform
  draw(frame, params, g, size) { ... },  // для 2D-мода: рисование через g
});
```

### Параметры

Как в API v1: `slider` (min, max, step, default), `toggle`, `select` (options), `text`, `font` (встроенные шрифты: JetBrains Mono, IBM Plex Mono, Space Mono), `color` (строка `#rrggbb`), `image` (картинка из кеша медиа, рисуется через `g.image`).

### Шейдерный мод

```js
shader: {
  uniforms: { uTime: "float", uRadius: "float", uBands: "float[8]" },
  fragment: /* glsl */ `
void main() {
  vec2 p = (vUv - vec2(0.5)) * vec2(uAspect, 1.0);
  gl_FragColor = vec4(uAccent, 1.0 - smoothstep(uRadius - 0.01, uRadius, length(p)));
}`,
},
update(frame, params) {
  return { uTime: frame.t, uRadius: 0.2 + 0.1 * frame.audio.rms, uBands: Array.from(frame.audio.bands) };
},
```

Приложение само добавляет пролог: `vUv` (0..1, ноль внизу слева), цвета темы в линейном RGB `uInk`, `uAccent`, `uGlow`, `uBg`, отношение сторон `uAspect`, `TAU` и шум (`hash12`, `hash22`, `gnoise`, `fbm`, `rot2`). Свои uniform объявляются в `uniforms` (типы `float`, `vec2`, `vec3`, `vec4`, массивы `float[N]`, `vec4[N]`), в GLSL их объявлять не нужно. Вывод — `gl_FragColor` без премультипликации, в линейном RGB. GLSL переводится в WGSL через naga: ошибка в шейдере показывается в инспекторе, а слот рисует заглушку.

### 2D-мод

`draw(frame, params, g, { w, h })` рисует слой размера `w × h`. Рисование без состояния: всё передаётся аргументом `style`.

| Вызов | Что делает |
| --- | --- |
| `lv.path()` | путь: `moveTo`, `lineTo`, `arcTo`, `arc(x, y, r, a0, a1, ccw)`, `circle`, `quadTo`, `rect`, `roundRect`, `close` |
| `g.fill(path, style)`, `g.stroke(path, style)` | заливка и обводка |
| `g.rect`, `g.roundRect`, `g.line` | сокращения |
| `g.erase(x, y, w, h, { x0, y0, x1, y1, from, to })` | стирание градиентом прозрачности (затухание краёв) |
| `g.clip(x, y, w, h, () => { ... })` | всё внутри функции обрезается прямоугольником |
| `g.text(text, x, y, style)`, `g.measure(text, style)` | текст и его ширина |
| `g.image(src, x, y, w, h, { opacity })`, `g.imageSize(src)` | картинка из параметра `image` |

`style`: `color` (линейный RGB `[r, g, b]`, как цвета темы), `alpha`, `opacity`, `gradient` (`{ type: "linear", x0, y0, x1, y1, stops }` или `{ type: "radial", x, y, r, stops }`, стоп — `[смещение, цвет, альфа]`), `width`, `cap`, `join`, `shadow` (`{ color, alpha, blur }`: тень заливки и свечение обводки), `font`, `size`, `align`, `baseline`.

Размеры удобно задавать для кадра 1080×1920 и умножать на `frame.size.h / 1920`: тогда превью, 1080p и 4K выглядят одинаково.

### Кадр

`frame` — тот же `FrameInput`, что в API v1: `t`, `loopT`, `beat`, `bar`, `bpm`, `audio` (`rms`, `onset`, `bands` — 8 полос, `spectrum` — 64 полосы), `midi` (`active`, `window`, `range`, `lookbehind`, `lookahead`), `wave` (`peaks`, `progress`, `fragment`), `theme` (`bg`, `ink`, `accent`, `accentGlow`, `glow`), `size`.

`lv`: `clamp`, `lerp`, `smoothstep`, `linearToSrgb`, `srgbToLinear`, `path`, `fonts`.

## Отличия от API v1

- Нет `api.THREE` и Canvas 2D: шейдер отдаётся строкой GLSL, 2D рисуется через `g`.
- Один файл с `defineMod` вместо фабрики с `init`, `resize`, `render`, `dispose`.
- `slot` и параметры только в коде, в манифесте их нет.
- Моды v1 не загружаются: формат несовместим, переносить их нужно вручную (см. `kick-tunnel` — перенос мода бригады).
