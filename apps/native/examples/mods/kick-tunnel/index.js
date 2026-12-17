// Kick Tunnel: шейдерный мод бригады 4 (перенесён с API v1 на v2).
//
// Кольца туннеля летят на зрителя со скоростью, привязанной к долям такта, и вздрагивают на ударах бочки.
// Кольцо у края кадра слушает басы, у центра верхние частоты, поэтому видно, где в треке звучит каждая партия.
// Картинка зависит только от frame и params: превью и экспорт совпадают.

const PATTERNS = ["КОЛЬЦА", "КОЛЬЦА И ЛУЧИ"];
const RAYS = 16;
const RAYS_GLSL = RAYS.toFixed(1);
const BEAT_PULSE = 0.35;
const BEAT_DECAY = 6;

export default defineMod({
  slot: "hero",
  params: {
    density: { kind: "slider", label: "ЧАСТОТА КОЛЕЦ", min: 2, max: 10, step: 0.5, default: 5 },
    speed: { kind: "slider", label: "КОЛЕЦ ЗА ДОЛЮ", min: 0, max: 2, step: 0.25, default: 0.5 },
    shape: { kind: "slider", label: "ФОРМА: КРУГ → КВАДРАТ", min: 0, max: 1, step: 0.01, default: 0.3 },
    kick: { kind: "slider", label: "ТОЛЧОК НА УДАРЕ", min: 0, max: 1, step: 0.01, default: 0.75 },
    glow: { kind: "slider", label: "СВЕЧЕНИЕ ЦЕНТРА", min: 0, max: 1, step: 0.01, default: 0.6 },
    spectrum: { kind: "toggle", label: "ЯРКОСТЬ ПО ЧАСТОТАМ", default: true },
    pattern: { kind: "select", label: "РИСУНОК", options: PATTERNS, default: "КОЛЬЦА" },
  },
  // Свои uniform объявляются здесь; vUv, uInk, uAccent, uGlow, uBg, uAspect и шум даёт приложение.
  shader: {
    uniforms: {
      uPx: "float", uTravel: "float", uDensity: "float", uShape: "float", uPulse: "float",
      uGlowAmount: "float", uSpectrum: "float", uRays: "float", uSpin: "float", uBands: "float[8]",
    },
    fragment: /* glsl */ `

// Уровень полосы по доле 0..1: 0 бас, 1 верх. Цикл с постоянной границей работает и в WebGL1.
float bandAt(float x) {
  int index = int(floor(clamp(x, 0.0, 0.999) * 8.0));
  float level = 0.0;
  for (int i = 0; i < 8; i++) {
    if (i == index) level = uBands[i];
  }
  return level;
}

void main() {
  // Координаты в высотах зоны, центр туннеля чуть выше середины.
  vec2 p = (vUv - vec2(0.5, 0.52)) * vec2(uAspect, 1.0);
  vec2 q = abs(p);
  // Суперэллипс: при uShape = 0 круг, при 1 почти квадрат.
  float n = mix(2.0, 10.0, uShape);
  float r = max(pow(pow(q.x, n) + pow(q.y, n), 1.0 / n), 1e-4);

  // Глубина туннеля в логарифме радиуса: одинаковый шаг колец в перспективе.
  float d = log(r) * uDensity - uTravel;
  float f = fract(d);
  float edge = min(f, 1.0 - f);
  float aa = uDensity / r * uPx * 1.5;
  float width = 0.035 + 0.06 * uPulse;
  float ring = 1.0 - smoothstep(width, width + aa, edge);

  float rMax = 0.5 * length(vec2(uAspect, 1.0));
  float depth = clamp(r / rMax, 0.0, 1.0);
  float level = bandAt(1.0 - depth);
  float bright = mix(0.6, 0.25 + 0.95 * level, uSpectrum);

  float angle = atan(p.y, p.x) / 6.2831853 + uSpin;
  float fa = fract(angle * ${RAYS_GLSL});
  float rayEdge = min(fa, 1.0 - fa);
  float rayAa = uPx / (r * 6.2831853) * ${RAYS_GLSL} * 1.5;
  float ray = (1.0 - smoothstep(0.02, 0.02 + rayAa, rayEdge)) * uRays * smoothstep(0.05, 0.3, r) * 0.45;

  // У самого центра кольца сливаются в муар, там их гасим.
  float near = smoothstep(0.015, 0.12, r);
  float lines = max(ring, ray) * bright * near;
  float glow = exp(-r * r / (0.012 + 0.025 * uPulse)) * uGlowAmount * (0.35 + 0.65 * uPulse);

  vec3 lineColor = mix(uInk, uAccent, clamp(0.2 + level * uSpectrum, 0.0, 1.0));
  lineColor = mix(lineColor, uGlow, uPulse * 0.6 * ring);
  vec3 color = mix(lineColor, uGlow, clamp(glow / (lines + glow + 1e-4), 0.0, 1.0));

  gl_FragColor = vec4(color, clamp(lines + glow, 0.0, 1.0));
}
  `,
  },
  update(frame, params, { h }) {
    const beatPhase = frame.beat - Math.floor(frame.beat);
    // Удар из анализа файла; без ударов в треке туннель всё равно дышит на долях.
    const hit = Math.max(lv.clamp(frame.audio.onset, 0, 1), BEAT_PULSE * Math.exp(-beatPhase * BEAT_DECAY));
    const pulse = lv.clamp(hit * params.kick, 0, 1);
    return {
      uPx: 1 / Math.max(1, h),
      // Целое число колец за фрагмент из целого числа тактов: петля сшивается без скачка.
      uTravel: frame.beat * params.speed + pulse * 0.35,
      uDensity: params.density,
      uShape: params.shape,
      uPulse: pulse,
      uGlowAmount: params.glow,
      uSpectrum: params.spectrum ? 1 : 0,
      uRays: params.pattern === PATTERNS[1] ? 1 : 0,
      uSpin: (frame.beat * params.speed) / 64,
      uBands: Array.from(frame.audio.bands, (b) => lv.clamp(b, 0, 1)),
    };
  },
});
