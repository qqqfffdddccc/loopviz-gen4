// Собрано build.ts из packages/modules-builtin/src/hero/petals.ts. Не править вручную.
// shim/three.ts
class Vector4 {
  x;
  y;
  z;
  w;
  constructor(x = 0, y = 0, z = 0, w = 0) {
    this.x = x;
    this.y = y;
    this.z = z;
    this.w = w;
  }
  set(x, y, z, w) {
    this.x = x;
    this.y = y;
    this.z = z;
    this.w = w;
    return this;
  }
}
// ../../../packages/mod-api/src/math.ts
function clamp(value, min, max) {
  return Math.min(max, Math.max(min, value));
}
// shim/define-hero.ts
function loopPhase(bar, loopBars) {
  const cycles = bar / Math.max(1, Math.round(loopBars));
  return cycles - Math.floor(cycles);
}
var HERO_COORD = `
vec2 heroCoord() {
  return (vUv - vec2(0.5)) * vec2(uAspect, 1.0);
}
`;
function splitUniforms(fragment) {
  const defines = new Map;
  for (const m of fragment.matchAll(/#define\s+(\w+)\s+([\w.]+)/g))
    defines.set(m[1], m[2]);
  const types = {};
  const body = fragment.replace(/^[ \t]*uniform\s+(\w+)\s+(\w+)\s*(?:\[\s*(\w+)\s*\])?\s*;[ \t]*$/gm, (_all, type, name, size) => {
    types[name] = size ? `${type}[${defines.get(size) ?? size}]` : type;
    return "";
  });
  return { types, body };
}
function plain(v) {
  if (typeof v === "number" || typeof v === "boolean")
    return v;
  if (ArrayBuffer.isView(v))
    return Array.from(v);
  if (Array.isArray(v))
    return v.flatMap((x) => plain(x));
  if (v && typeof v === "object" && "x" in v) {
    const o = v;
    return [o.x, o.y, o.z, o.w].filter((c) => c !== undefined);
  }
  return 0;
}
function defineHero(spec) {
  const { types, body } = splitUniforms(spec.fragment);
  let instance = null;
  return defineMod({
    slot: "hero",
    name: spec.meta.name,
    params: spec.meta.params,
    shader: { fragment: HERO_COORD + body, uniforms: types },
    update(frame, values, size) {
      instance ??= spec.setup();
      instance.update(frame, values, { w: size.w, h: size.h, aspect: size.w / Math.max(1, size.h) });
      const out = {};
      for (const [name, u] of Object.entries(instance.uniforms))
        out[name] = plain(u.value);
      return out;
    }
  });
}

// ../../../packages/modules-builtin/src/hero/petal-motion.ts
var MAX_PETALS = 48;
var TAU = Math.PI * 2;
var VERTICAL_MARGIN = 1.3;
var EDGE_FADE = 0.14;
function hash01(index, salt) {
  let h = (Math.imul(index + 1, 2654435761) ^ Math.imul(salt + 1, 2246822507)) >>> 0;
  h ^= h >>> 16;
  h = Math.imul(h, 2146121005) >>> 0;
  h ^= h >>> 15;
  h = Math.imul(h, 2221713035) >>> 0;
  h ^= h >>> 16;
  return (h >>> 0) / 4294967296;
}
function petalSeeds(count = MAX_PETALS) {
  const seeds = [];
  for (let i = 0;i < count; i++) {
    const depth = hash01(i, 1);
    seeds.push({
      index: i,
      x: hash01(i, 2) - 0.5,
      v0: hash01(i, 3),
      depth,
      sizeRoll: hash01(i, 4),
      opacityRoll: hash01(i, 5),
      squashRoll: hash01(i, 6),
      rotation: hash01(i, 7) * TAU,
      swayX: 0.5 + hash01(i, 8),
      swayY: 0.5 + hash01(i, 9),
      phaseX: hash01(i, 10),
      phaseY: hash01(i, 11),
      phaseR: hash01(i, 12),
      harmonicX: hash01(i, 13) < 0.5 ? 1 : 2,
      harmonicY: hash01(i, 14) < 0.5 ? 1 : 2,
      fallCycles: depth > 0.6 ? 2 : 1,
      accentRoll: hash01(i, 15)
    });
  }
  return seeds.sort((a, b) => b.depth - a.depth || a.index - b.index);
}
function petalState(seed, phase, options) {
  const { aspect, drift, size, dof, focus } = options;
  const v = fract(seed.v0 - seed.fallCycles * phase);
  const swayAmount = drift * 0.07 * (0.6 + seed.depth);
  const x = seed.x * (aspect + 0.3) + swayAmount * seed.swayX * Math.sin(TAU * (seed.harmonicX * phase + seed.phaseX));
  const y = (v - 0.5) * VERTICAL_MARGIN + drift * 0.03 * seed.swayY * Math.sin(TAU * (seed.harmonicY * phase + seed.phaseY));
  const radius = size * (0.03 + 0.06 * seed.sizeRoll) * (0.5 + 1.3 * seed.depth);
  const blur = 0.003 + dof * 0.12 * Math.abs(seed.depth - focus);
  const edge = smooth(0, EDGE_FADE, v) * smooth(1, 1 - EDGE_FADE, v);
  const opacity = (0.45 + 0.5 * seed.opacityRoll) * edge;
  return {
    x,
    y,
    radius,
    blur,
    rotation: seed.rotation + 0.9 * Math.sin(TAU * (phase + seed.phaseR)),
    squash: 0.5 + 0.25 * seed.squashRoll,
    opacity
  };
}
function beatPulse(beat, index, decay = 5) {
  return Math.exp(-decay * fract(beat + index % 2 * 0.5));
}
function fract(value) {
  return value - Math.floor(value);
}
function smooth(edge0, edge1, x) {
  const k = Math.min(1, Math.max(0, (x - edge0) / (edge1 - edge0)));
  return k * k * (3 - 2 * k);
}

// ../../../packages/modules-builtin/src/hero/petals.ts
var FRAGMENT = `
#define PETALS ${MAX_PETALS}
// x, y, радиус, размытие (в высотах зоны)
uniform vec4 uA[PETALS];
// поворот, сжатие по ширине, жар акцента 0..1, непрозрачность
uniform vec4 uB[PETALS];

void main() {
  vec2 p = heroCoord();
  vec3 acc = vec3(0.0);
  float transmit = 1.0;

  // Лепестки приходят от ближних к дальним: накапливаем спереди назад.
  for (int i = 0; i < PETALS; i++) {
    vec4 a = uA[i];
    vec4 b = uB[i];
    if (b.w <= 0.0) continue;

    vec2 d = p - a.xy;
    float reach = a.z * 1.7 + a.w * 2.6;
    if (dot(d, d) > reach * reach) continue;

    d = rot2(d, -b.x);
    float along = clamp(d.x / (2.0 * a.z) + 0.5, 0.0, 1.0);
    d.y /= b.y * mix(1.15, 0.55, along);
    d.x *= d.x > 0.0 ? 1.0 : 1.3;
    float sdf = (length(d) - a.z) * mix(b.y, 1.0, 0.45);

    float cover = 1.0 - smoothstep(-a.w, a.w, sdf);
    // Расфокус размазывает форму: пик светлеет, пока площадь растёт.
    cover *= (a.z * a.z) / (a.z * a.z + 0.35 * a.w * a.w);
    float shade = 0.62 + 0.38 * (1.0 - along);
    float opacity = clamp(cover * b.w * shade, 0.0, 1.0);

    vec3 hotColor = mix(uAccent, uGlow, smoothstep(0.7, 1.0, b.z) * 0.55);
    vec3 c = mix(uInk, hotColor, smoothstep(0.05, 0.45, b.z));
    acc += transmit * opacity * c;
    transmit *= 1.0 - opacity;
  }

  float alpha = 1.0 - transmit;
  vec3 col = acc / max(alpha, 1e-4);
  gl_FragColor = vec4(col, alpha);
}
`;
var params2 = {
  count: { kind: "slider", label: "КОЛИЧЕСТВО", min: 6, max: MAX_PETALS, step: 1, default: 30 },
  size: { kind: "slider", label: "РАЗМЕР", min: 0.4, max: 2.2, step: 0.05, default: 1.15 },
  dof: { kind: "slider", label: "ГЛУБИНА РЕЗКОСТИ", min: 0, max: 1, step: 0.01, default: 0.65 },
  focus: { kind: "slider", label: "ПЛОСКОСТЬ ФОКУСА", min: 0, max: 1, step: 0.01, default: 0.55 },
  drift: { kind: "slider", label: "ДРЕЙФ", min: 0, max: 1, step: 0.01, default: 0.6 },
  accentShare: { kind: "slider", label: "ДОЛЯ АКЦЕНТНЫХ", min: 0, max: 0.5, step: 0.01, default: 0.14 },
  beatGlow: { kind: "slider", label: "СВЕЧЕНИЕ НА БИТЕ", min: 0, max: 1, step: 0.01, default: 0.8 },
  loopBars: { kind: "slider", label: "ПЕТЛЯ ДВИЖЕНИЯ, ТАКТОВ", min: 1, max: 8, step: 1, default: 4 }
};
var heroPetals = defineHero({
  meta: { id: "builtin.hero.petals", name: "Petal Drift", params: params2 },
  fragment: FRAGMENT,
  setup() {
    let seeds = [];
    let seedCount = -1;
    const uniforms = {
      uA: { value: Array.from({ length: MAX_PETALS }, () => new Vector4) },
      uB: { value: Array.from({ length: MAX_PETALS }, () => new Vector4) }
    };
    return {
      uniforms,
      update: (frame, values, view) => {
        const count = Math.round(clamp(values.count, 1, MAX_PETALS));
        if (count !== seedCount) {
          seedCount = count;
          seeds = petalSeeds(count);
        }
        const phase = loopPhase(frame.bar, values.loopBars);
        const hit = clamp(frame.audio.onset, 0, 1);
        const options = { aspect: view.aspect, drift: values.drift, size: values.size, dof: values.dof, focus: values.focus };
        for (let i = 0;i < MAX_PETALS; i++) {
          const a = uniforms.uA.value[i];
          const b = uniforms.uB.value[i];
          const seed = seeds[i];
          if (!a || !b)
            continue;
          if (!seed) {
            b.set(0, 1, 0, 0);
            continue;
          }
          const state = petalState(seed, phase, options);
          const accented = seed.accentRoll < values.accentShare;
          const pulse = Math.max(beatPulse(frame.beat, seed.index), hit * 0.7);
          const hot = accented ? clamp(0.62 + values.beatGlow * 0.5 * pulse, 0, 1) : 0;
          const radius = accented ? state.radius * 1.15 : state.radius;
          const blur = accented ? state.blur * 0.7 : state.blur;
          const opacity = accented ? Math.min(1, state.opacity * 1.7 + 0.1 * pulse) : state.opacity;
          a.set(state.x, state.y, radius, blur);
          b.set(state.rotation, state.squash, hot, opacity);
        }
      }
    };
  }
});

// .gen/petals.ts
var petals_default = heroPetals;
export {
  petals_default as default
};
