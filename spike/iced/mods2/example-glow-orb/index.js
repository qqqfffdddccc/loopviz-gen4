// Шейдерный мод v2: GLSL-фрагмент строкой и объявление своих uniform.
// Приложение само добавляет пролог: vUv, цвета темы (uInk, uAccent, uGlow, uBg), uAspect, шум (hash12, gnoise, fbm, rot2).

export default defineMod({
  slot: "hero",
  params: {
    size: { kind: "slider", label: "РАЗМЕР", min: 0.1, max: 0.45, step: 0.01, default: 0.26 },
    softness: { kind: "slider", label: "МЯГКОСТЬ КРАЯ", min: 0.02, max: 0.3, step: 0.005, default: 0.09 },
    wobble: { kind: "slider", label: "ВОЛНЕНИЕ КРАЯ", min: 0, max: 1, step: 0.01, default: 0.5 },
    pulse: { kind: "slider", label: "ДЫХАНИЕ ОТ ГРОМКОСТИ", min: 0, max: 1, step: 0.01, default: 0.6 },
    flash: { kind: "slider", label: "ВСПЫШКА НА УДАРЕ", min: 0, max: 1, step: 0.01, default: 0.7 },
  },
  shader: {
    uniforms: { uTime: "float", uRadius: "float", uSoft: "float", uWobble: "float", uFlash: "float" },
    fragment: /* glsl */ `
void main() {
  vec2 p = (vUv - vec2(0.5)) * vec2(uAspect, 1.0);
  float r = length(p);
  float angle = atan(p.y, p.x);

  float wobble = gnoise(vec2(cos(angle), sin(angle)) * 1.4 + vec2(uTime * 0.3, 0.0), 0.0) * 0.07 * uWobble;
  float radius = uRadius * (1.0 + wobble);

  float body = 1.0 - smoothstep(radius - uSoft, radius + uSoft, r);
  float core = exp(-pow(r / (radius * 0.6), 2.0)) * (0.55 + 0.7 * uFlash);
  float halo = exp(-max(r - radius, 0.0) / (uSoft * 2.5)) * 0.22;

  vec3 color = mix(uInk, uAccent, smoothstep(0.0, 0.9, core));
  color = mix(color, uGlow, clamp(uFlash, 0.0, 1.0) * core);

  float alpha = clamp(max(body * (0.5 + 0.5 * core), halo * (1.0 - body)), 0.0, 1.0);
  gl_FragColor = vec4(color, alpha);
}
`,
  },
  // Чистая функция от кадра и параметров: возвращает значения uniform.
  update(frame, params) {
    return {
      uTime: frame.t,
      uRadius: params.size * (1 + 0.3 * params.pulse * lv.clamp(frame.audio.rms, 0, 1)),
      uSoft: params.softness,
      uWobble: params.wobble,
      uFlash: lv.clamp(params.flash * frame.audio.onset, 0, 1),
    };
  },
});
