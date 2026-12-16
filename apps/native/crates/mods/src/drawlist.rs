//! Список команд рисования 2D-мода. Мод копит команды в JS (`g.fill`, `g.text`, ...), сюда приходит JSON,
//! здесь он превращается в типизированный список: пути kurbo, цвета, готовые глифы. Список можно отдать рендеру
//! в другом потоке: в нём только данные.

use kurbo::{Arc as KArc, BezPath, Point, RoundedRect, Shape, Vec2};
use serde::Deserialize;

use crate::fonts::Fonts;

/// RGBA без премультипликации, sRGB 0..1 (как цвет канваса).
pub type Rgba = [f32; 4];

#[derive(Clone, Debug)]
pub struct Shadow {
    pub color: Rgba,
    /// sigma = blur / 2, как у тени канваса.
    pub sigma: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cap {
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Join {
    Miter,
    Round,
    Bevel,
}

#[derive(Clone, Debug)]
pub enum GradientKind {
    Linear { p0: Point, p1: Point },
    Radial { center: Point, radius: f64 },
}

#[derive(Clone, Debug)]
pub struct Gradient {
    pub kind: GradientKind,
    /// (смещение 0..1, цвет).
    pub stops: Vec<(f32, Rgba)>,
}

#[derive(Clone, Debug)]
pub enum Paint {
    Solid(Rgba),
    Gradient(Gradient),
}

#[derive(Clone, Debug)]
pub enum Item {
    Fill { path: BezPath, paint: Paint, shadow: Option<Shadow>, rrect: Option<RoundedRect> },
    Stroke { path: BezPath, color: Rgba, width: f32, cap: Cap, join: Join, glow: Option<Shadow> },
    /// Начало обрезки: всё до PopClip рисуется внутри пути.
    PushClip { path: BezPath },
    PopClip,
    /// Стирание линейным градиентом прозрачности (destination-out).
    Erase { path: BezPath, p0: Point, p1: Point, from: f32, to: f32 },
    Glyphs { face: u32, size: f32, color: Rgba, glyphs: Vec<(u16, f32, f32)> },
    Image { image: std::sync::Arc<crate::images::Image>, rect: kurbo::Rect, opacity: f32 },
}

#[derive(Clone, Debug, Default)]
pub struct DrawList {
    pub items: Vec<Item>,
}

#[derive(Deserialize, Default)]
struct ShadowIn {
    color: [f32; 3],
    #[serde(default = "one")]
    alpha: f32,
    #[serde(default)]
    blur: f32,
}

fn one() -> f32 {
    1.0
}

#[derive(Deserialize)]
struct GradientIn {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    x0: f64,
    #[serde(default)]
    y0: f64,
    #[serde(default)]
    x1: f64,
    #[serde(default)]
    y1: f64,
    #[serde(default)]
    x: f64,
    #[serde(default)]
    y: f64,
    #[serde(default)]
    r: f64,
    stops: Vec<(f32, [f32; 3], f32)>,
}

#[derive(Deserialize, Default)]
struct StyleIn {
    color: Option<[f32; 3]>,
    alpha: Option<f32>,
    opacity: Option<f32>,
    width: Option<f32>,
    cap: Option<String>,
    join: Option<String>,
    gradient: Option<GradientIn>,
    shadow: Option<ShadowIn>,
    font: Option<String>,
    size: Option<f32>,
    align: Option<String>,
    baseline: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
enum CmdIn {
    Fill {
        path: (usize, usize),
        #[serde(flatten)]
        style: StyleIn,
    },
    Stroke {
        path: (usize, usize),
        #[serde(flatten)]
        style: StyleIn,
    },
    Erase {
        path: (usize, usize),
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        from: f32,
        to: f32,
    },
    Text {
        text: String,
        x: f32,
        y: f32,
        #[serde(flatten)]
        style: StyleIn,
    },
    Push {
        path: (usize, usize),
    },
    Pop,
    Image {
        src: String,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        #[serde(default = "one")]
        opacity: f32,
    },
}

fn linear_to_srgb8(c: f32) -> f32 {
    (loopviz_core::theme::linear_to_srgb(c) * 255.0).round() / 255.0
}

/// Цвет как `linearToCss(rgb, alpha)` в канвасе (8 бит на канал и альфу), opacity умножается сверху (globalAlpha).
fn css(rgb: [f32; 3], alpha: f32, opacity: f32) -> Rgba {
    let a8 = (alpha.clamp(0.0, 1.0) * 255.0).round() / 255.0;
    [linear_to_srgb8(rgb[0]), linear_to_srgb8(rgb[1]), linear_to_srgb8(rgb[2]), a8 * opacity.clamp(0.0, 1.0)]
}

impl StyleIn {
    fn rgba(&self) -> Rgba {
        css(self.color.unwrap_or([0.0; 3]), self.alpha.unwrap_or(1.0), self.opacity.unwrap_or(1.0))
    }

    fn paint(&self) -> Paint {
        let Some(g) = &self.gradient else { return Paint::Solid(self.rgba()) };
        let opacity = self.opacity.unwrap_or(1.0);
        let kind = match g.kind.as_str() {
            "radial" => GradientKind::Radial { center: Point::new(g.x, g.y), radius: g.r.max(1e-3) },
            _ => GradientKind::Linear { p0: Point::new(g.x0, g.y0), p1: Point::new(g.x1, g.y1) },
        };
        Paint::Gradient(Gradient { kind, stops: g.stops.iter().map(|(o, rgb, a)| (o.clamp(0.0, 1.0), css(*rgb, *a, opacity))).collect() })
    }

    fn shadow(&self, own_alpha: f32) -> Option<Shadow> {
        self.shadow.as_ref().filter(|s| s.blur > 0.0 && s.alpha > 0.0).map(|s| {
            let mut c = css(s.color, s.alpha, 1.0);
            // Тень канваса берёт альфу самой фигуры.
            c[3] *= own_alpha;
            Shadow { color: c, sigma: s.blur / 2.0 }
        })
    }

    fn cap(&self) -> Cap {
        match self.cap.as_deref() {
            Some("round") => Cap::Round,
            Some("square") => Cap::Square,
            _ => Cap::Butt,
        }
    }

    fn join(&self) -> Join {
        match self.join.as_deref() {
            Some("round") => Join::Round,
            Some("bevel") => Join::Bevel,
            _ => Join::Miter,
        }
    }
}

/// Дуга окружности кубиками, не больше четверти круга на кусок.
fn arc(p: &mut BezPath, c: Point, r: f64, start: f64, sweep: f64) {
    let a = KArc::new(c, Vec2::new(r, r), start, sweep, 0.0);
    a.to_cubic_beziers(0.01, |p1, p2, p3| p.curve_to(p1, p2, p3));
}

/// CanvasRenderingContext2D.arcTo.
fn arc_to(p: &mut BezPath, p0: Point, p1: Point, p2: Point, r: f64) -> Point {
    let (v1, v2) = (p0 - p1, p2 - p1);
    let (l1, l2) = (v1.hypot(), v2.hypot());
    if r <= 0.0 || l1 < 1e-9 || l2 < 1e-9 || v1.cross(v2).abs() < 1e-9 * l1 * l2 {
        p.line_to(p1);
        return p1;
    }
    let (u1, u2) = (v1 / l1, v2 / l2);
    let half = u1.dot(u2).clamp(-1.0, 1.0).acos() / 2.0;
    let d = r / half.tan();
    let (t1, t2) = (p1 + u1 * d, p1 + u2 * d);
    let bis = (u1 + u2).normalize();
    let c = p1 + bis * (r / half.sin());
    p.line_to(t1);
    let a1 = (t1 - c).atan2();
    let a2 = (t2 - c).atan2();
    let mut sweep = a2 - a1;
    while sweep > std::f64::consts::PI {
        sweep -= std::f64::consts::TAU;
    }
    while sweep < -std::f64::consts::PI {
        sweep += std::f64::consts::TAU;
    }
    arc(p, c, r, a1, sweep);
    t2
}

fn round_rect(x: f64, y: f64, w: f64, h: f64, r: f64) -> RoundedRect {
    let (x0, x1) = if w >= 0.0 { (x, x + w) } else { (x + w, x) };
    let (y0, y1) = if h >= 0.0 { (y, y + h) } else { (y + h, y) };
    RoundedRect::new(x0, y0, x1, y1, r.max(0.0).min((x1 - x0) / 2.0).min((y1 - y0) / 2.0))
}

/// Путь из плоского массива: код операции и аргументы (1 M x y, 2 L x y, 3 arcTo x1 y1 x2 y2 r,
/// 4 roundRect x y w h r, 5 arc x y r a0 a1 ccw, 6 quad cx cy x y, 7 close).
/// Если путь — ровно один roundRect, он возвращается и отдельно (быстрые тени).
fn build_path(ops: &[f64]) -> (BezPath, Option<RoundedRect>) {
    let num = |j: usize| ops.get(j).copied().unwrap_or(0.0);
    let mut p = BezPath::new();
    let mut cur = Point::ZERO;
    let mut has = false;
    let mut only_rrect = None;
    let mut i = 0;
    let mut count = 0;
    while i < ops.len() {
        count += 1;
        match ops[i] as u32 {
            1 => {
                cur = Point::new(num(i + 1), num(i + 2));
                p.move_to(cur);
                has = true;
                i += 3;
            }
            2 => {
                cur = Point::new(num(i + 1), num(i + 2));
                if has { p.line_to(cur) } else { p.move_to(cur) }
                has = true;
                i += 3;
            }
            3 => {
                let (p1, p2, r) = (Point::new(num(i + 1), num(i + 2)), Point::new(num(i + 3), num(i + 4)), num(i + 5));
                if !has {
                    p.move_to(p1);
                    cur = p1;
                    has = true;
                }
                cur = arc_to(&mut p, cur, p1, p2, r);
                i += 6;
            }
            4 => {
                let rr = round_rect(num(i + 1), num(i + 2), num(i + 3), num(i + 4), num(i + 5));
                p.extend(rr.path_elements(0.01));
                only_rrect = Some(rr);
                cur = Point::new(num(i + 1), num(i + 2));
                has = true;
                i += 6;
            }
            5 => {
                let (c, r, a0, a1, ccw) = (Point::new(num(i + 1), num(i + 2)), num(i + 3), num(i + 4), num(i + 5), num(i + 6) != 0.0);
                let start = c + Vec2::new(r * a0.cos(), r * a0.sin());
                if has { p.line_to(start) } else { p.move_to(start) }
                // Канвас: при обходе на полный круг и больше рисуется ровно окружность.
                let tau = std::f64::consts::TAU;
                let mut sweep = a1 - a0;
                if !ccw {
                    if sweep >= tau { sweep = tau } else { sweep = sweep.rem_euclid(tau) }
                } else if -sweep >= tau {
                    sweep = -tau
                } else {
                    sweep = -((-sweep).rem_euclid(tau))
                }
                if r > 0.0 && sweep != 0.0 {
                    arc(&mut p, c, r, a0, sweep);
                }
                cur = c + Vec2::new(r * (a0 + sweep).cos(), r * (a0 + sweep).sin());
                has = true;
                i += 7;
            }
            6 => {
                let (c1, to) = (Point::new(num(i + 1), num(i + 2)), Point::new(num(i + 3), num(i + 4)));
                if !has {
                    p.move_to(c1);
                    has = true;
                }
                p.quad_to(c1, to);
                cur = to;
                i += 5;
            }
            7 => {
                p.close_path();
                i += 1;
            }
            _ => i += 1,
        }
    }
    (p, if count == 1 { only_rrect } else { None })
}

impl DrawList {
    /// JSON из `__draw` -> типизированный список. Текст раскладывается в глифы здесь, на стороне мода.
    /// `nums` — числа путей кадра (Float64Array из JS), команды ссылаются на них парой [смещение, длина].
    pub fn parse(json: &str, nums: &[f64], fonts: &Fonts, images: &crate::images::ImageStore) -> Result<DrawList, String> {
        let cmds: Vec<CmdIn> = serde_json::from_str(json).map_err(|e| format!("список команд: {e}"))?;
        let slice = |(at, len): (usize, usize)| nums.get(at..at.saturating_add(len)).unwrap_or(&[]);
        let mut items = Vec::with_capacity(cmds.len());
        for cmd in cmds {
            match cmd {
                CmdIn::Fill { path, style } => {
                    let (path, rrect) = build_path(slice(path));
                    let paint = style.paint();
                    let own = match &paint {
                        Paint::Solid(c) => c[3],
                        Paint::Gradient(_) => 1.0,
                    };
                    items.push(Item::Fill { path, shadow: style.shadow(own), paint, rrect });
                }
                CmdIn::Stroke { path, style } => {
                    let (path, _) = build_path(slice(path));
                    let color = style.rgba();
                    items.push(Item::Stroke { path, color, width: style.width.unwrap_or(1.0), cap: style.cap(), join: style.join(), glow: style.shadow(color[3]) });
                }
                CmdIn::Push { path } => items.push(Item::PushClip { path: build_path(slice(path)).0 }),
                CmdIn::Image { src, x, y, w, h, opacity } => {
                    if let Some(image) = images.get(&src) {
                        items.push(Item::Image { image, rect: kurbo::Rect::new(x, y, x + w, y + h), opacity: opacity.clamp(0.0, 1.0) });
                    }
                }
                CmdIn::Pop => items.push(Item::PopClip),
                CmdIn::Erase { path, x0, y0, x1, y1, from, to } => {
                    let (path, _) = build_path(slice(path));
                    items.push(Item::Erase {
                        path,
                        p0: Point::new(x0 as f64, y0 as f64),
                        p1: Point::new(x1 as f64, y1 as f64),
                        from: from.clamp(0.0, 1.0),
                        to: to.clamp(0.0, 1.0),
                    });
                }
                CmdIn::Text { text, x, y, style } => {
                    let family = style.font.as_deref().unwrap_or("JetBrains Mono");
                    let size = style.size.unwrap_or(16.0);
                    let width = fonts.measure(family, size, &text);
                    let left = match style.align.as_deref() {
                        Some("center") => x - width / 2.0,
                        Some("right") | Some("end") => x - width,
                        _ => x,
                    };
                    // База вниз до целого пикселя, как в Chromium.
                    let base = (y + fonts.baseline_offset(family, size, style.baseline.as_deref().unwrap_or("alphabetic"))).floor();
                    let color = style.rgba();
                    // Глифы одного лица идут одной группой.
                    let mut runs: Vec<(u32, Vec<(u16, f32, f32)>)> = Vec::new();
                    for g in fonts.layout(family, size, &text) {
                        match runs.last_mut() {
                            Some((face, list)) if *face == g.face => list.push((g.id, left + g.x, base)),
                            _ => runs.push((g.face, vec![(g.id, left + g.x, base)])),
                        }
                    }
                    for (face, glyphs) in runs {
                        items.push(Item::Glyphs { face, size, color, glyphs });
                    }
                }
            }
        }
        Ok(DrawList { items })
    }
}
