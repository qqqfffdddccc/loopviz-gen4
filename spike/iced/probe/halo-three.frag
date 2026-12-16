
varying vec2 vUv;
uniform vec3 uInk;
uniform vec3 uAccent;
uniform vec3 uGlow;
uniform vec3 uBg;
uniform float uAspect;

#define TAU 6.28318530718


#define MAX_OCTAVES 5

vec2 hash22(vec2 p) {
  vec3 q = fract(vec3(p.xyx) * vec3(0.1031, 0.1030, 0.0973));
  q += dot(q, q.yzx + 33.33);
  return fract((q.xx + q.yz) * q.zy);
}

float hash12(vec2 p) {
  vec3 q = fract(vec3(p.xyx) * 0.1031);
  q += dot(q, q.yzx + 33.33);
  return fract((q.x + q.y) * q.z);
}

// Градиентный шум в диапазоне примерно -1..1. perY > 0 замыкает решётку по y: поле повторяется при сдвиге на perY ячеек.
float gnoise(vec2 p, float perY) {
  vec2 i = floor(p);
  vec2 f = fract(p);
  vec2 u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
  float y0 = i.y;
  float y1 = i.y + 1.0;
  if (perY > 0.0) {
    y0 = mod(y0, perY);
    y1 = mod(y1, perY);
  }
  vec2 g00 = hash22(vec2(i.x, y0)) * 2.0 - 1.0;
  vec2 g10 = hash22(vec2(i.x + 1.0, y0)) * 2.0 - 1.0;
  vec2 g01 = hash22(vec2(i.x, y1)) * 2.0 - 1.0;
  vec2 g11 = hash22(vec2(i.x + 1.0, y1)) * 2.0 - 1.0;
  float n00 = dot(g00, f);
  float n10 = dot(g10, f - vec2(1.0, 0.0));
  float n01 = dot(g01, f - vec2(0.0, 1.0));
  float n11 = dot(g11, f - vec2(1.0, 1.0));
  return mix(mix(n00, n10, u.x), mix(n01, n11, u.x), u.y) * 1.6;
}

// fbm с целым числом октав (<= MAX_OCTAVES). Сдвиги между октавами целые по y, поэтому период по y сохраняется.
float fbm(vec2 p, float perY, int octaves) {
  float sum = 0.0;
  float amp = 0.5;
  float norm = 0.0;
  for (int i = 0; i < MAX_OCTAVES; i++) {
    if (i >= octaves) break;
    sum += amp * gnoise(p, perY);
    norm += amp;
    p = p * 2.0 + vec2(31.7, 11.0);
    perY *= 2.0;
    amp *= 0.5;
  }
  return sum / norm;
}

vec2 rot2(vec2 p, float a) {
  float c = cos(a);
  float s = sin(a);
  return vec2(c * p.x - s * p.y, s * p.x + c * p.y);
}

// Координаты текущего пикселя в высотах зоны: центр в нуле, y вверх.
vec2 heroCoord() {
  return (vUv - vec2(0.5)) * vec2(uAspect, 1.0);
}


// depth 0: бледное, почти белое небо; depth 1: глубокое дневное.
vec3 skyZenith(float depth) {
  vec3 pale = mix(vec3(0.96), uAccent, 0.5);
  vec3 deep = mix(pow(uAccent, vec3(2.4)), uAccent * uAccent, 0.25);
  float d = clamp(depth, 0.0, 1.0);
  return mix(pale, deep, d * (0.45 + 0.55 * d));
}

vec3 skyHorizon(float depth) {
  float d = clamp(depth, 0.0, 1.0);
  return mix(vec3(0.985), mix(vec3(1.0), uAccent, 0.55), 0.25 + 0.75 * d);
}

// y в координатах heroCoord (-0.5 внизу, 0.5 вверху).
vec3 skyGradient(float y, float depth) {
  float k = smoothstep(-0.6, 0.6, y);
  return mix(skyHorizon(depth), skyZenith(depth), k * k * (3.0 - 2.0 * k));
}

// Тень облака: серо-голубая, заметно темнее бледного неба, чтобы белые облака читались на любой глубине.
vec3 skyCloudShade(float depth) {
  vec3 grey = vec3(0.58, 0.65, 0.76);
  return mix(grey, uAccent * 0.62, 0.3) * (1.0 - 0.18 * clamp(depth, 0.0, 1.0));
}

// Освещённая часть облака: почти белая с каплей цвета свечения темы.
vec3 skyCloudLit() {
  return mix(vec3(1.0), uGlow, 0.08);
}

#define MOTES 20
#define SW 4
uniform float uTheta;
uniform float uDepth;
uniform float uSunY;
uniform float uHaloR;
uniform float uHaloI;
uniform float uDogsI;
uniform float uPillar;
uniform float uHaze;
uniform float uGlowK;
uniform float uCoreR;
uniform float uFlick;
uniform float uSoft;
uniform float uBloom;
uniform float uWobble;
uniform float uKick;
uniform float uSwR[SW];
uniform float uSwW[SW];
uniform float uSwA[SW];

vec3 spectrum(float t) {
  return 0.5 + 0.5 * cos(TAU * (t + vec3(0.0, 0.33, 0.67)));
}

// Мягкий внутренний край и спад наружу: профиль кольца 22 градуса.
float ringProfile(float r, float radius, float wIn, float wOut) {
  float d = r - radius;
  return smoothstep(-wIn, 0.0, d) * exp(-max(d, 0.0) / wOut);
}

// Веер лучей: две сетки спиц вращаются навстречу друг другу, полный оборот сетки кратен периоду петли.
// Три отсчёта по углу дают дешёвое радиальное размытие, ширина спиц растёт с мягкостью.
float rayFan(float a, float soft) {
  float e1 = mix(110.0, 34.0, soft);
  float e2 = mix(200.0, 64.0, soft);
  float da = 0.004 + 0.022 * soft;
  float sum = 0.0;
  for (int i = -1; i <= 1; i++) {
    float b = a + float(i) * da;
    float w = i == 0 ? 0.5 : 0.25;
    sum += w * (pow(abs(cos(b * 3.0 + 0.4 - uTheta)), e1) + 0.6 * pow(abs(cos(b * 5.0 + 1.1 + uTheta)), e2));
  }
  return sum;
}

// Пылинки и боке: мягкие диски поднимаются вверх, число кругов за петлю целое, мерцание кратно периоду.
float moteField(vec2 p, vec2 sun) {
  float acc = 0.0;
  float ph = uTheta / TAU;
  float near = 0.55 + 0.9 * exp(-length(p - sun) * 1.6);
  for (int i = 0; i < MOTES; i++) {
    float fi = float(i);
    vec2 h = hash22(vec2(fi * 1.713 + 3.1, 7.7));
    vec2 g = hash22(vec2(fi * 2.371 + 11.3, 1.9));
    float lap = 1.0 + floor(g.x * 2.0);
    float rise = fract(h.y + ph * lap);
    float sway = 1.0 + floor(g.y * 3.0);
    vec2 c = vec2((h.x - 0.5) * (uAspect + 0.2) + 0.03 * sin(uTheta * sway + h.x * TAU), mix(-0.58, 0.58, rise));
    float rad = mix(0.005, 0.02, g.y * g.y) * (1.0 + 0.5 * uSoft) * (1.0 + 0.6 * uFlick * g.x);
    vec2 d = p - c;
    float d2 = dot(d, d);
    if (d2 > 6.0 * rad * rad) continue;
    float dist = sqrt(d2);
    float rimD = (dist - rad * 0.8) / (rad * 0.3);
    float disc = smoothstep(rad * 1.15, rad * 0.4, dist) + 0.35 * exp(-rimD * rimD);
    float fade = smoothstep(0.0, 0.14, rise) * (1.0 - smoothstep(0.78, 1.0, rise));
    float tw = pow(0.5 + 0.5 * sin(uTheta * (2.0 + floor(h.x * 3.0)) + g.x * TAU), 2.0);
    acc += disc * fade * (0.25 + 0.75 * tw) * (0.5 + 0.9 * uFlick * tw) * near * (0.4 + 0.6 * g.y);
  }
  return acc;
}

// Искорки света в столбе: ячейки едут вниз на целое число рядов за петлю, мигают с целой частотой.
float pillarSparkles(vec2 q, float pw) {
  float ph = uTheta / TAU;
  vec2 g = vec2(q.x * 150.0, -q.y * 26.0 - ph * 8.0);
  vec2 id = floor(g);
  vec2 f = fract(g) - 0.5;
  float h = hash12(id);
  if (h < 0.78) return 0.0;
  vec2 off = (hash22(id + 13.0) - 0.5) * 0.5;
  vec2 e = f - off;
  float shape = exp(-dot(e, e) * 36.0);
  float k = 1.0 + floor((h - 0.78) / 0.22 * 2.99);
  float tw = pow(0.5 + 0.5 * sin(uTheta * k + h * 91.0), 4.0);
  float below = max(-q.y, 0.0);
  float column = exp(-(q.x * q.x) / (pw * pw * 1.6));
  return shape * tw * column * smoothstep(-0.04, 0.02, -q.y) * exp(-below / 0.38);
}

void main() {
  vec2 p = heroCoord();
  vec2 loop = vec2(cos(uTheta), sin(uTheta));
  float ph = uTheta / TAU;
  float soft = uSoft;
  // Лёгкое дыхание положения солнца: гармоники петли, поэтому стык бесшовный.
  vec2 sun = vec2(0.012 * sin(uTheta), uSunY + 0.005 * sin(2.0 * uTheta + 1.0));
  vec2 q = p - sun;
  float r = length(q);
  float a = atan(q.y, q.x + 1e-5);

  vec3 sky = skyGradient(p.y, uDepth);
  vec3 tint = mix(vec3(1.0), uGlow, 0.18);
  vec3 cool = mix(tint, uAccent * 1.25, 0.3);

  float wideGlow = exp(-r * 2.6);
  float midGlow = exp(-r * r / 0.05);
  sky = mix(sky, mix(skyHorizon(uDepth), vec3(1.0), 0.5), wideGlow * 0.3);

  // Кольцо чуть дышит: низкочастотный шум по углу, движется по кругу в пространстве шума.
  float wob = gnoise(vec2(cos(a), sin(a)) * 2.2 + loop * 0.9 + vec2(4.0, 1.0), 0.0);
  float haloR = uHaloR * (1.0 + uWobble * wob);

  // Небо внутри кольца чуть темнее, как на фотографиях гало.
  float inside = smoothstep(haloR, haloR * 0.3, r);
  sky *= 1.0 - uHaloI * 0.03 * inside * (1.0 - midGlow);

  vec3 light = vec3(0.0);

  // Солнце: яркое ядро и два слоя ореола.
  float core = exp(-(r * r) / (uCoreR * uCoreR));
  float disc = 1.0 - smoothstep(uCoreR * 0.55, uCoreR * mix(0.95, 1.5, soft), r);
  light += tint * (core * 2.4 + disc * 3.0) * uGlowK;
  light += tint * midGlow * 0.5 * uGlowK;
  light += tint * wideGlow * 0.22 * uGlowK;

  // Широкое мягкое свечение: три слоя радиусов, набухает на кике.
  float bloomK = soft * uBloom * 1.4;
  float bloom = exp(-r * r / 0.012) * 0.45 + exp(-r * r / 0.09) * 0.3 + exp(-r * r / 0.5) * 0.16;
  light += tint * bloom * bloomK;

  // Гало 22 градуса с дисперсией: красный край внутри, синий снаружи. Края размыты слайдером СВЕЧЕНИЕ.
  float azimuth = 0.8 + 0.2 * sin(a * 3.0 + 1.3) + 0.35 * pow(abs(cos(a)), 8.0);
  float wIn = mix(0.007, 0.024, soft);
  float wOut = haloR * mix(0.17, 0.26, soft);
  vec3 ring = vec3(
    ringProfile(r, haloR * 0.986, wIn, wOut),
    ringProfile(r, haloR, wIn, wOut),
    ringProfile(r, haloR * 1.014, wIn, wOut)
  );
  vec3 ringCol = mix(vec3(ring.g), ring, 0.4) * tint;
  light += ringCol * azimuth * uHaloI * 0.55;

  // Ударные волны от онсетов: расширяющиеся кольца с лёгкой дисперсией.
  for (int i = 0; i < SW; i++) {
    float al = uSwA[i];
    if (al <= 0.0) continue;
    float w = uSwW[i] * (1.0 + 1.2 * soft);
    float d = (r - uSwR[i]) / w;
    vec3 sw = vec3(exp(-(d + 0.3) * (d + 0.3)), exp(-d * d), exp(-(d - 0.3) * (d - 0.3)));
    float fill = exp(-max(-d, 0.0) * 0.5) * step(d, 0.0) * 0.08;
    light += tint * (mix(vec3(sw.g), sw, 0.35) + fill) * al * 0.8 * (0.85 + 0.15 * sin(a * 2.0 + 0.7));
  }

  // Верхняя касательная дуга: касается гало сверху и уходит в стороны.
  float arcR = haloR * 1.6;
  vec2 arcC = vec2(0.0, haloR + arcR);
  float arcSigned = length(q - arcC) - arcR;
  float arcMask = smoothstep(haloR * 1.45, haloR * 0.25, abs(q.x)) * smoothstep(arcC.y + 0.01, arcC.y - 0.03, q.y);
  float arc = exp(-(arcSigned * arcSigned) / (0.00009 * (1.0 + 4.0 * soft))) * arcMask;
  vec3 arcCol = mix(vec3(1.0), spectrum(clamp(0.5 + arcSigned * 28.0, 0.0, 0.7)), 0.3);
  light += arcCol * tint * arc * uHaloI * 0.16 * (1.0 + 0.4 * soft);

  // Паргелии на высоте солнца с хвостом наружу. Покачиваются по гармоникам петли, левый и правый в противофазе.
  float side = abs(q.x);
  float sgn = q.x >= 0.0 ? 1.0 : -1.0;
  float dogX = uHaloR * (1.03 + 0.015 * sin(2.0 * uTheta));
  vec2 dd = vec2(side - dogX, q.y - 0.006 * sgn * sin(uTheta));
  vec2 ds = dd * vec2(1.0, 1.7);
  float spot = exp(-dot(ds, ds) / (0.00022 * (1.0 + 1.6 * soft)));
  float outer = max(side - dogX, 0.0);
  float tail = exp(-abs(q.y) / (0.0055 * (1.0 + 1.5 * soft))) * exp(-outer / 0.17) * smoothstep(dogX * 0.9, dogX * 1.02, side);
  vec3 dogCol = mix(vec3(1.0, 0.8, 0.7), vec3(0.72, 0.86, 1.0), smoothstep(0.0, 0.2, outer));
  light += dogCol * tint * (spot * 1.1 + tail * 0.4) * uDogsI;

  // Слабый паргелический круг по горизонту солнца.
  light += cool * exp(-abs(q.y) / 0.0035) * exp(-side * 1.5) * 0.04 * uHaloI;

  // Анаморфная горизонтальная полоса: тонкое ядро и широкий слабый шлейф, ширина дышит.
  float flareW = 0.004 + 0.007 * soft;
  float flareLen = 1.0 + 0.1 * sin(uTheta + 0.5);
  float flare = exp(-abs(q.y) / (flareW * (1.0 + 0.15 * sin(2.0 * uTheta)))) * exp(-side * 1.7 / flareLen) * 0.38
    + exp(-abs(q.y) / 0.03) * exp(-side * 2.6 / flareLen) * 0.1;
  light += cool * flare * soft * uBloom * (0.7 + 0.8 * uKick);

  // Призраки линзы на оси через центр кадра: сдвигаются вместе с солнцем.
  for (int i = 0; i < 4; i++) {
    float fi = float(i);
    float t = fi < 3.0 ? -0.7 - 0.9 * fi : 0.55;
    vec2 gp = sun * t;
    float gs = 0.022 + 0.011 * fi;
    float gd = length(p - gp);
    float rimD = (gd - gs) / (gs * (0.3 + 0.5 * soft));
    float rim = exp(-rimD * rimD);
    float body = exp(-(gd * gd) / (gs * gs * 0.8));
    vec3 gcol = mix(vec3(1.0), spectrum(0.08 + 0.22 * fi), 0.45) * tint;
    light += gcol * (rim * 0.6 + body * 0.4) * 0.045 * soft * (0.7 + 0.3 * sin(uTheta + fi * 1.7)) * (0.6 + 0.9 * uKick);
  }

  // Вертикальный столб света: вниз сильнее и шире, вверх короче. Края размыты, ширина дышит.
  float below = max(-q.y, 0.0);
  float above = max(q.y, 0.0);
  float pw = (0.014 + below * 0.11 + above * 0.03) * (1.0 + 0.6 * soft) * (1.0 + 0.06 * sin(2.0 * uTheta));
  float rawStreak = 0.62 + 0.38 * gnoise(vec2(q.x * 85.0, below * 1.7 + 3.0 - ph * 2.0), 2.0);
  float streak = mix(1.0, rawStreak, 1.0 - 0.45 * soft);
  float column = exp(-(q.x * q.x) / (pw * pw));
  float downBeam = column * smoothstep(0.0, 0.05, below) * exp(-below / 0.5) * streak;
  float upBeam = column * smoothstep(0.0, 0.03, above) * exp(-above / 0.2) * 0.45;
  light += cool * (downBeam * 2.6 + upBeam * 1.4) * uPillar * uGlowK;
  light += cool * pillarSparkles(q, pw) * (0.35 + 1.5 * uFlick) * uPillar * 1.6;

  // Лучи бликов: вращающийся и дышащий веер, на верхних полосах вспыхивает бусинами вдоль спиц.
  float breath = 1.0 + 0.18 * sin(2.0 * uTheta);
  float spikes = rayFan(a, soft);
  float flicker = 1.0 + uFlick * sin(a * 7.0 + uTheta * 3.0) * 0.8;
  float beads = pow(0.5 + 0.5 * sin(r * 70.0 - uTheta * 8.0 + a * 3.0), 3.0);
  float reach = 3.4 - 0.5 * sin(uTheta + 1.0);
  light += tint * spikes * flicker * (1.0 + 2.0 * uFlick * beads) * breath * exp(-r * reach) * 0.45 * (0.4 + 0.6 * uGlowK);

  // Тонкая дымка перистых облаков, скользит вбок на целый период шума за петлю.
  vec2 hp = vec2(p.y * 4.6 + 7.0 + loop.x * 0.25, p.x * 1.4 + 2.0 - ph * 2.0 + loop.y * 0.25);
  float n = fbm(hp, 2.0, 4);
  float wisps = smoothstep(0.02, 0.6, n);
  float lit = 0.45 + exp(-r * 2.2);
  light += tint * wisps * lit * uHaze * 0.2 * smoothstep(-0.5, 0.2, p.y);

  // Дрейфующая пыль и боке.
  light += tint * moteField(p, sun) * 0.2 * (0.45 + 0.55 * soft);

  vec3 col = 1.0 - (1.0 - sky) * exp(-light);
  col += (hash12(gl_FragCoord.xy) - 0.5) / 255.0;
  gl_FragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
}
