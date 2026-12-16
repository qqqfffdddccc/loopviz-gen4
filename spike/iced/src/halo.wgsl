// Порт packages/modules-builtin/src/hero/sky/halo.ts (+ HERO_PRELUDE, SKY_GLSL, NOISE_GLSL) с GLSL на WGSL.
// Отличия от GLSL: mod() и smoothstep() с обратными краями переписаны явно, массивы uniform упакованы в vec4.

struct U {
  a: vec4<f32>,      // theta, depth, sunY, haloR
  b: vec4<f32>,      // haloI, dogsI, pillar, haze
  c: vec4<f32>,      // glowK, coreR, flick, soft
  d: vec4<f32>,      // bloom, wobble, kick, aspect
  accent: vec4<f32>, // rgb линейный, w = 1 если цель не sRGB и нужно кодировать вручную
  glow: vec4<f32>,
  sw_r: vec4<f32>,
  sw_w: vec4<f32>,
  sw_a: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: U;

const TAU: f32 = 6.28318530718;
const MOTES: i32 = 20;

fn uTheta() -> f32 { return u.a.x; }
fn uAspect() -> f32 { return u.d.w; }
fn uFlick() -> f32 { return u.c.z; }
fn uSoft() -> f32 { return u.c.w; }

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
  let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
  let y = f32(vi & 2u) * 2.0 - 1.0;
  var o: VsOut;
  o.pos = vec4<f32>(x, y, 0.0, 1.0);
  o.uv = vec2<f32>(x, y) * 0.5 + 0.5;
  return o;
}

// GLSL smoothstep допускает edge0 > edge1, шейдер этим пользуется.
fn ss(e0: f32, e1: f32, x: f32) -> f32 {
  let t = clamp((x - e0) / (e1 - e0), 0.0, 1.0);
  return t * t * (3.0 - 2.0 * t);
}

fn gmod(x: f32, y: f32) -> f32 { return x - y * floor(x / y); }

// ---------- NOISE_GLSL ----------
fn hash22(p: vec2<f32>) -> vec2<f32> {
  var q = fract(vec3<f32>(p.x, p.y, p.x) * vec3<f32>(0.1031, 0.1030, 0.0973));
  q += dot(q, q.yzx + 33.33);
  return fract((q.xx + q.yz) * q.zy);
}

fn hash12(p: vec2<f32>) -> f32 {
  var q = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
  q += dot(q, q.yzx + 33.33);
  return fract((q.x + q.y) * q.z);
}

fn gnoise(p: vec2<f32>, perY: f32) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let uu = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
  var y0 = i.y;
  var y1 = i.y + 1.0;
  if (perY > 0.0) {
    y0 = gmod(y0, perY);
    y1 = gmod(y1, perY);
  }
  let g00 = hash22(vec2<f32>(i.x, y0)) * 2.0 - 1.0;
  let g10 = hash22(vec2<f32>(i.x + 1.0, y0)) * 2.0 - 1.0;
  let g01 = hash22(vec2<f32>(i.x, y1)) * 2.0 - 1.0;
  let g11 = hash22(vec2<f32>(i.x + 1.0, y1)) * 2.0 - 1.0;
  let n00 = dot(g00, f);
  let n10 = dot(g10, f - vec2<f32>(1.0, 0.0));
  let n01 = dot(g01, f - vec2<f32>(0.0, 1.0));
  let n11 = dot(g11, f - vec2<f32>(1.0, 1.0));
  return mix(mix(n00, n10, uu.x), mix(n01, n11, uu.x), uu.y) * 1.6;
}

fn fbm(p0: vec2<f32>, perY0: f32, octaves: i32) -> f32 {
  var p = p0;
  var perY = perY0;
  var sum = 0.0;
  var amp = 0.5;
  var norm = 0.0;
  for (var i = 0; i < 5; i++) {
    if (i >= octaves) { break; }
    sum += amp * gnoise(p, perY);
    norm += amp;
    p = p * 2.0 + vec2<f32>(31.7, 11.0);
    perY *= 2.0;
    amp *= 0.5;
  }
  return sum / norm;
}

// ---------- SKY_GLSL ----------
fn skyZenith(depth: f32) -> vec3<f32> {
  let accent = u.accent.rgb;
  let pale = mix(vec3<f32>(0.96), accent, 0.5);
  let deep = mix(pow(accent, vec3<f32>(2.4)), accent * accent, 0.25);
  let d = clamp(depth, 0.0, 1.0);
  return mix(pale, deep, d * (0.45 + 0.55 * d));
}

fn skyHorizon(depth: f32) -> vec3<f32> {
  let d = clamp(depth, 0.0, 1.0);
  return mix(vec3<f32>(0.985), mix(vec3<f32>(1.0), u.accent.rgb, 0.55), 0.25 + 0.75 * d);
}

fn skyGradient(y: f32, depth: f32) -> vec3<f32> {
  let k = ss(-0.6, 0.6, y);
  return mix(skyHorizon(depth), skyZenith(depth), k * k * (3.0 - 2.0 * k));
}

// ---------- halo.ts ----------
fn spectrum(t: f32) -> vec3<f32> {
  return 0.5 + 0.5 * cos(TAU * (t + vec3<f32>(0.0, 0.33, 0.67)));
}

fn ringProfile(r: f32, radius: f32, wIn: f32, wOut: f32) -> f32 {
  let d = r - radius;
  return ss(-wIn, 0.0, d) * exp(-max(d, 0.0) / wOut);
}

fn rayFan(a: f32, soft: f32) -> f32 {
  let e1 = mix(110.0, 34.0, soft);
  let e2 = mix(200.0, 64.0, soft);
  let da = 0.004 + 0.022 * soft;
  var sum = 0.0;
  for (var i = -1; i <= 1; i++) {
    let b = a + f32(i) * da;
    let w = select(0.25, 0.5, i == 0);
    sum += w * (pow(abs(cos(b * 3.0 + 0.4 - uTheta())), e1) + 0.6 * pow(abs(cos(b * 5.0 + 1.1 + uTheta())), e2));
  }
  return sum;
}

fn moteField(p: vec2<f32>, sun: vec2<f32>) -> f32 {
  var acc = 0.0;
  let th = uTheta();
  let ph = th / TAU;
  let near = 0.55 + 0.9 * exp(-length(p - sun) * 1.6);
  for (var i = 0; i < MOTES; i++) {
    let fi = f32(i);
    let h = hash22(vec2<f32>(fi * 1.713 + 3.1, 7.7));
    let g = hash22(vec2<f32>(fi * 2.371 + 11.3, 1.9));
    let lap = 1.0 + floor(g.x * 2.0);
    let rise = fract(h.y + ph * lap);
    let sway = 1.0 + floor(g.y * 3.0);
    let c = vec2<f32>((h.x - 0.5) * (uAspect() + 0.2) + 0.03 * sin(th * sway + h.x * TAU), mix(-0.58, 0.58, rise));
    let rad = mix(0.005, 0.02, g.y * g.y) * (1.0 + 0.5 * uSoft()) * (1.0 + 0.6 * uFlick() * g.x);
    let d = p - c;
    let d2 = dot(d, d);
    if (d2 > 6.0 * rad * rad) { continue; }
    let dist = sqrt(d2);
    let rimD = (dist - rad * 0.8) / (rad * 0.3);
    let disc = ss(rad * 1.15, rad * 0.4, dist) + 0.35 * exp(-rimD * rimD);
    let fade = ss(0.0, 0.14, rise) * (1.0 - ss(0.78, 1.0, rise));
    let tw = pow(0.5 + 0.5 * sin(th * (2.0 + floor(h.x * 3.0)) + g.x * TAU), 2.0);
    acc += disc * fade * (0.25 + 0.75 * tw) * (0.5 + 0.9 * uFlick() * tw) * near * (0.4 + 0.6 * g.y);
  }
  return acc;
}

fn pillarSparkles(q: vec2<f32>, pw: f32) -> f32 {
  let ph = uTheta() / TAU;
  let g = vec2<f32>(q.x * 150.0, -q.y * 26.0 - ph * 8.0);
  let id = floor(g);
  let f = fract(g) - 0.5;
  let h = hash12(id);
  if (h < 0.78) { return 0.0; }
  let off = (hash22(id + 13.0) - 0.5) * 0.5;
  let e = f - off;
  let shape = exp(-dot(e, e) * 36.0);
  let k = 1.0 + floor((h - 0.78) / 0.22 * 2.99);
  let tw = pow(0.5 + 0.5 * sin(uTheta() * k + h * 91.0), 4.0);
  let below = max(-q.y, 0.0);
  let column = exp(-(q.x * q.x) / (pw * pw * 1.6));
  return shape * tw * column * ss(-0.04, 0.02, -q.y) * exp(-below / 0.38);
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
  let lo = c * 12.92;
  let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
  return select(hi, lo, c <= vec3<f32>(0.0031308));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
  let uTh = u.a.x;
  let uDepth = u.a.y;
  let uSunY = u.a.z;
  let uHaloR = u.a.w;
  let uHaloI = u.b.x;
  let uDogsI = u.b.y;
  let uPillar = u.b.z;
  let uHaze = u.b.w;
  let uGlowK = u.c.x;
  let uCoreR = u.c.y;
  let uFl = u.c.z;
  let soft = u.c.w;
  let uBloom = u.d.x;
  let uWobble = u.d.y;
  let uKick = u.d.z;
  let uGlow = u.glow.rgb;
  let uAccent = u.accent.rgb;

  let p = (in.uv - vec2<f32>(0.5)) * vec2<f32>(uAspect(), 1.0);
  let lp = vec2<f32>(cos(uTh), sin(uTh));
  let ph = uTh / TAU;
  let sun = vec2<f32>(0.012 * sin(uTh), uSunY + 0.005 * sin(2.0 * uTh + 1.0));
  let q = p - sun;
  let r = length(q);
  let a = atan2(q.y, q.x + 1e-5);

  var sky = skyGradient(p.y, uDepth);
  let tint = mix(vec3<f32>(1.0), uGlow, 0.18);
  let cool = mix(tint, uAccent * 1.25, 0.3);

  let wideGlow = exp(-r * 2.6);
  let midGlow = exp(-r * r / 0.05);
  sky = mix(sky, mix(skyHorizon(uDepth), vec3<f32>(1.0), 0.5), wideGlow * 0.3);

  let wob = gnoise(vec2<f32>(cos(a), sin(a)) * 2.2 + lp * 0.9 + vec2<f32>(4.0, 1.0), 0.0);
  let haloR = uHaloR * (1.0 + uWobble * wob);

  let inside = ss(haloR, haloR * 0.3, r);
  sky *= 1.0 - uHaloI * 0.03 * inside * (1.0 - midGlow);

  var light = vec3<f32>(0.0);

  let core = exp(-(r * r) / (uCoreR * uCoreR));
  let disc = 1.0 - ss(uCoreR * 0.55, uCoreR * mix(0.95, 1.5, soft), r);
  light += tint * (core * 2.4 + disc * 3.0) * uGlowK;
  light += tint * midGlow * 0.5 * uGlowK;
  light += tint * wideGlow * 0.22 * uGlowK;

  let bloomK = soft * uBloom * 1.4;
  let bloom = exp(-r * r / 0.012) * 0.45 + exp(-r * r / 0.09) * 0.3 + exp(-r * r / 0.5) * 0.16;
  light += tint * bloom * bloomK;

  let azimuth = 0.8 + 0.2 * sin(a * 3.0 + 1.3) + 0.35 * pow(abs(cos(a)), 8.0);
  let wIn = mix(0.007, 0.024, soft);
  let wOut = haloR * mix(0.17, 0.26, soft);
  let ring = vec3<f32>(
    ringProfile(r, haloR * 0.986, wIn, wOut),
    ringProfile(r, haloR, wIn, wOut),
    ringProfile(r, haloR * 1.014, wIn, wOut)
  );
  let ringCol = mix(vec3<f32>(ring.g), ring, 0.4) * tint;
  light += ringCol * azimuth * uHaloI * 0.55;

  // Ударные волны от онсетов.
  for (var i = 0; i < 4; i++) {
    let al = u.sw_a[i];
    if (al <= 0.0) { continue; }
    let w = u.sw_w[i] * (1.0 + 1.2 * soft);
    let d = (r - u.sw_r[i]) / w;
    let sw = vec3<f32>(exp(-(d + 0.3) * (d + 0.3)), exp(-d * d), exp(-(d - 0.3) * (d - 0.3)));
    let fill = exp(-max(-d, 0.0) * 0.5) * step(d, 0.0) * 0.08;
    light += tint * (mix(vec3<f32>(sw.g), sw, 0.35) + fill) * al * 0.8 * (0.85 + 0.15 * sin(a * 2.0 + 0.7));
  }

  // Верхняя касательная дуга.
  let arcR = haloR * 1.6;
  let arcC = vec2<f32>(0.0, haloR + arcR);
  let arcSigned = length(q - arcC) - arcR;
  let arcMask = ss(haloR * 1.45, haloR * 0.25, abs(q.x)) * ss(arcC.y + 0.01, arcC.y - 0.03, q.y);
  let arc = exp(-(arcSigned * arcSigned) / (0.00009 * (1.0 + 4.0 * soft))) * arcMask;
  let arcCol = mix(vec3<f32>(1.0), spectrum(clamp(0.5 + arcSigned * 28.0, 0.0, 0.7)), 0.3);
  light += arcCol * tint * arc * uHaloI * 0.16 * (1.0 + 0.4 * soft);

  // Паргелии.
  let side = abs(q.x);
  let sgn = select(-1.0, 1.0, q.x >= 0.0);
  let dogX = uHaloR * (1.03 + 0.015 * sin(2.0 * uTh));
  let dd = vec2<f32>(side - dogX, q.y - 0.006 * sgn * sin(uTh));
  let ds = dd * vec2<f32>(1.0, 1.7);
  let spot = exp(-dot(ds, ds) / (0.00022 * (1.0 + 1.6 * soft)));
  let outer = max(side - dogX, 0.0);
  let tail = exp(-abs(q.y) / (0.0055 * (1.0 + 1.5 * soft))) * exp(-outer / 0.17) * ss(dogX * 0.9, dogX * 1.02, side);
  let dogCol = mix(vec3<f32>(1.0, 0.8, 0.7), vec3<f32>(0.72, 0.86, 1.0), ss(0.0, 0.2, outer));
  light += dogCol * tint * (spot * 1.1 + tail * 0.4) * uDogsI;

  light += cool * exp(-abs(q.y) / 0.0035) * exp(-side * 1.5) * 0.04 * uHaloI;

  // Анаморфная полоса.
  let flareW = 0.004 + 0.007 * soft;
  let flareLen = 1.0 + 0.1 * sin(uTh + 0.5);
  let flare = exp(-abs(q.y) / (flareW * (1.0 + 0.15 * sin(2.0 * uTh)))) * exp(-side * 1.7 / flareLen) * 0.38
    + exp(-abs(q.y) / 0.03) * exp(-side * 2.6 / flareLen) * 0.1;
  light += cool * flare * soft * uBloom * (0.7 + 0.8 * uKick);

  // Призраки линзы.
  for (var i = 0; i < 4; i++) {
    let fi = f32(i);
    let t = select(0.55, -0.7 - 0.9 * fi, fi < 3.0);
    let gp = sun * t;
    let gs = 0.022 + 0.011 * fi;
    let gd = length(p - gp);
    let rimD = (gd - gs) / (gs * (0.3 + 0.5 * soft));
    let rim = exp(-rimD * rimD);
    let body = exp(-(gd * gd) / (gs * gs * 0.8));
    let gcol = mix(vec3<f32>(1.0), spectrum(0.08 + 0.22 * fi), 0.45) * tint;
    light += gcol * (rim * 0.6 + body * 0.4) * 0.045 * soft * (0.7 + 0.3 * sin(uTh + fi * 1.7)) * (0.6 + 0.9 * uKick);
  }

  // Столб света.
  let below = max(-q.y, 0.0);
  let above = max(q.y, 0.0);
  let pw = (0.014 + below * 0.11 + above * 0.03) * (1.0 + 0.6 * soft) * (1.0 + 0.06 * sin(2.0 * uTh));
  let rawStreak = 0.62 + 0.38 * gnoise(vec2<f32>(q.x * 85.0, below * 1.7 + 3.0 - ph * 2.0), 2.0);
  let streak = mix(1.0, rawStreak, 1.0 - 0.45 * soft);
  let column = exp(-(q.x * q.x) / (pw * pw));
  let downBeam = column * ss(0.0, 0.05, below) * exp(-below / 0.5) * streak;
  let upBeam = column * ss(0.0, 0.03, above) * exp(-above / 0.2) * 0.45;
  light += cool * (downBeam * 2.6 + upBeam * 1.4) * uPillar * uGlowK;
  light += cool * pillarSparkles(q, pw) * (0.35 + 1.5 * uFl) * uPillar * 1.6;

  // Лучи бликов.
  let breath = 1.0 + 0.18 * sin(2.0 * uTh);
  let spikes = rayFan(a, soft);
  let flicker = 1.0 + uFl * sin(a * 7.0 + uTh * 3.0) * 0.8;
  let beads = pow(0.5 + 0.5 * sin(r * 70.0 - uTh * 8.0 + a * 3.0), 3.0);
  let reach = 3.4 - 0.5 * sin(uTh + 1.0);
  light += tint * spikes * flicker * (1.0 + 2.0 * uFl * beads) * breath * exp(-r * reach) * 0.45 * (0.4 + 0.6 * uGlowK);

  // Перистая дымка.
  let hp = vec2<f32>(p.y * 4.6 + 7.0 + lp.x * 0.25, p.x * 1.4 + 2.0 - ph * 2.0 + lp.y * 0.25);
  let n = fbm(hp, 2.0, 4);
  let wisps = ss(0.02, 0.6, n);
  let lit = 0.45 + exp(-r * 2.2);
  light += tint * wisps * lit * uHaze * 0.2 * ss(-0.5, 0.2, p.y);

  light += tint * moteField(p, sun) * 0.2 * (0.45 + 0.55 * soft);

  var col = 1.0 - (1.0 - sky) * exp(-light);
  col += (hash12(in.pos.xy) - 0.5) / 255.0;
  col = clamp(col, vec3<f32>(0.0), vec3<f32>(1.0));
  if (u.accent.w > 0.5) {
    col = linear_to_srgb(col);
  }
  return vec4<f32>(col, 1.0);
}
