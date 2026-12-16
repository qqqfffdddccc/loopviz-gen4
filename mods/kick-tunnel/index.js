// Kick Tunnel: hero-мод бригады 4 на WebGL.
//
// Кольца туннеля летят на зрителя со скоростью, привязанной к долям такта, и вздрагивают на ударах бочки.
// Кольцо у края кадра слушает басы, у центра верхние частоты, поэтому видно, где в треке звучит каждая партия.
// Картинка зависит только от frame и params, без накопления состояния: превью и экспорт совпадают.

/**
 * @typedef {import("../loopviz-mod-api").FrameInput} FrameInput
 * @typedef {{
 *   density: number,
 *   speed: number,
 *   shape: number,
 *   kick: number,
 *   glow: number,
 *   spectrum: boolean,
 *   pattern: string,
 * }} TunnelParams
 */

const PATTERNS = ["КОЛЬЦА", "КОЛЬЦА И ЛУЧИ"];
const RAYS = 16;
const BEAT_PULSE = 0.35;
const BEAT_DECAY = 6;

/** @param {import("../loopviz-mod-api").ModApi} api */
export default function (api) {
  const { THREE, clamp } = api;

  const fragmentShader = /* glsl */ `
    varying vec2 vUv;
    uniform vec3 uInk;
    uniform vec3 uAccent;
    uniform vec3 uGlow;
    uniform float uAspect;
    uniform float uPx;
    uniform float uTravel;
    uniform float uDensity;
    uniform float uShape;
    uniform float uPulse;
    uniform float uGlowAmount;
    uniform float uSpectrum;
    uniform float uRays;
    uniform float uSpin;
    uniform float uBands[8];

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
      float fa = fract(angle * ${RAYS.toFixed(1)});
      float rayEdge = min(fa, 1.0 - fa);
      float rayAa = uPx / (r * 6.2831853) * ${RAYS.toFixed(1)} * 1.5;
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
  `;

  return api.defineModule(
    {
      id: "kick-tunnel",
      slot: "hero",
      name: "Kick Tunnel",
      surface: "webgl",
      params: {
        density: { kind: "slider", label: "ЧАСТОТА КОЛЕЦ", min: 2, max: 10, step: 0.5, default: 5 },
        speed: { kind: "slider", label: "КОЛЕЦ ЗА ДОЛЮ", min: 0, max: 2, step: 0.25, default: 0.5 },
        shape: { kind: "slider", label: "ФОРМА: КРУГ → КВАДРАТ", min: 0, max: 1, step: 0.01, default: 0.3 },
        kick: { kind: "slider", label: "ТОЛЧОК НА УДАРЕ", min: 0, max: 1, step: 0.01, default: 0.75 },
        glow: { kind: "slider", label: "СВЕЧЕНИЕ ЦЕНТРА", min: 0, max: 1, step: 0.01, default: 0.6 },
        spectrum: { kind: "toggle", label: "ЯРКОСТЬ ПО ЧАСТОТАМ", default: true },
        pattern: { kind: "select", label: "РИСУНОК", options: PATTERNS, default: "КОЛЬЦА" },
      },
    },
    () => {
      let gl = null;
      let material = null;
      let aspect = 1;
      let px = 1 / 1920;

      return {
        init(ctx) {
          if (ctx.surface !== "webgl") throw new Error("нужна webgl-поверхность");
          gl = ctx;
          material = new THREE.ShaderMaterial({
            vertexShader: ctx.helpers.fullscreenVertex,
            fragmentShader,
            blending: THREE.NoBlending,
            depthTest: false,
            depthWrite: false,
            uniforms: {
              uInk: { value: new THREE.Vector3() },
              uAccent: { value: new THREE.Vector3() },
              uGlow: { value: new THREE.Vector3() },
              uAspect: { value: 1 },
              uPx: { value: px },
              uTravel: { value: 0 },
              uDensity: { value: 5 },
              uShape: { value: 0.3 },
              uPulse: { value: 0 },
              uGlowAmount: { value: 0.6 },
              uSpectrum: { value: 1 },
              uRays: { value: 0 },
              uSpin: { value: 0 },
              uBands: { value: new Array(8).fill(0) },
            },
          });
        },

        resize(w, h) {
          aspect = w / Math.max(1, h);
          px = 1 / Math.max(1, h);
        },

        /**
         * @param {FrameInput} frame
         * @param {TunnelParams} params
         */
        render(frame, params) {
          if (!gl || !material) return;
          const u = material.uniforms;
          const beatPhase = frame.beat - Math.floor(frame.beat);
          // Удар из анализа файла; без ударов в треке туннель всё равно дышит на долях.
          const hit = Math.max(clamp(frame.audio.onset, 0, 1), BEAT_PULSE * Math.exp(-beatPhase * BEAT_DECAY));
          const pulse = clamp(hit * params.kick, 0, 1);

          u.uInk.value.set(...frame.theme.ink);
          u.uAccent.value.set(...frame.theme.accent);
          u.uGlow.value.set(...frame.theme.accentGlow);
          u.uAspect.value = aspect;
          u.uPx.value = px;
          // Целое число колец за фрагмент из целого числа тактов: петля сшивается без скачка.
          u.uTravel.value = frame.beat * params.speed + pulse * 0.35;
          u.uDensity.value = params.density;
          u.uShape.value = params.shape;
          u.uPulse.value = pulse;
          u.uGlowAmount.value = params.glow;
          u.uSpectrum.value = params.spectrum ? 1 : 0;
          u.uRays.value = params.pattern === PATTERNS[1] ? 1 : 0;
          u.uSpin.value = (frame.beat * params.speed) / 64;
          const bands = u.uBands.value;
          for (let i = 0; i < 8; i++) bands[i] = clamp(frame.audio.bands[i] ?? 0, 0, 1);
          gl.helpers.renderFullscreenPass(material);
        },

        dispose() {
          material?.dispose();
          material = null;
          gl = null;
        },
      };
    },
  );
}
