//! `Painter` модов v2 на tiny-skia: растеризует список команд, который мод собрал в JS.
//! Семантика повторяет то подмножество Canvas 2D, которым пользуются модули LoopViz:
//! цвет как в `linearToCss` (sRGB, 8 бит), arcTo/roundRect, тень с sigma = blur / 2, стирание градиентом, текст.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use serde::Deserialize;
use serde_json::Value;
use tiny_skia::{
    BlendMode, Color, FillRule, GradientStop, LineCap, LinearGradient, Paint, PathBuilder, Pixmap, PixmapPaint, Point,
    Shader, SpreadMode, Stroke, Transform,
};

// ---------- переключатели экспериментов (читаются один раз) ----------

/// Переключатели, которыми подбиралось совпадение с WebKit. По умолчанию выбраны лучшие варианты.
struct Flags {
    ysnap: bool,
    gauss: bool,
    text_gamma: f32,
    text_mode: String,
    lcd_filter: bool,
    no_shadow: bool,
    text_snap: String,
}

fn flags() -> &'static Flags {
    static FLAGS: std::sync::OnceLock<Flags> = std::sync::OnceLock::new();
    FLAGS.get_or_init(|| {
        let var = |k: &str| std::env::var(k).unwrap_or_default();
        Flags {
            ysnap: var("SPIKE_YSNAP") != "0",
            gauss: var("SPIKE_BLUR") == "gauss",
            text_gamma: var("SPIKE_TEXT_GAMMA").parse().unwrap_or(1.0),
            text_mode: var("SPIKE_TEXT"),
            lcd_filter: var("SPIKE_TEXT_LCDFILTER") == "1",
            no_shadow: var("SPIKE_NOSHADOW") == "1",
            text_snap: var("SPIKE_TEXT_SNAP"),
        }
    })
}

// ---------- шрифты ----------

pub struct Fonts {
    faces: HashMap<String, ttf_parser::Face<'static>>,
    /// FreeType: тот же растеризатор глифов, что у WebKitGTK (хинтинг slight, серое сглаживание).
    ft: HashMap<String, freetype::Face>,
    _ft_lib: freetype::Library,
    /// Распакованные sfnt-файлы (для vello).
    pub(crate) sfnt: HashMap<String, &'static [u8]>,
    /// Как считать базовую линию `middle`: по округлённым ascent/descent (как FontMetrics в WebKit) или точно.
    round_metrics: bool,
}

/// WOFF 1.0 -> sfnt (TrueType/OpenType): таблицы распаковываются zlib, каталог собирается заново.
pub fn woff_to_sfnt(data: &[u8]) -> Result<Vec<u8>, String> {
    let be32 = |o: usize| u32::from_be_bytes(data[o..o + 4].try_into().unwrap());
    let be16 = |o: usize| u16::from_be_bytes(data[o..o + 2].try_into().unwrap());
    if data.len() < 44 || &data[0..4] != b"wOFF" {
        return Err("не WOFF 1.0".into());
    }
    let flavor = be32(4);
    let num = be16(12) as usize;
    let mut tables = Vec::new();
    for i in 0..num {
        let e = 44 + i * 20;
        let (tag, off, comp, orig, sum) = (be32(e), be32(e + 4) as usize, be32(e + 8) as usize, be32(e + 12) as usize, be32(e + 16));
        let raw = &data[off..off + comp];
        let bytes = if comp < orig {
            let mut out = Vec::with_capacity(orig);
            flate2::read::ZlibDecoder::new(raw).read_to_end(&mut out).map_err(|e| e.to_string())?;
            out
        } else {
            raw.to_vec()
        };
        tables.push((tag, sum, bytes));
    }
    let mut out = Vec::new();
    out.extend_from_slice(&flavor.to_be_bytes());
    out.extend_from_slice(&(num as u16).to_be_bytes());
    let pow2 = 1usize << (usize::BITS - 1 - num.leading_zeros());
    out.extend_from_slice(&((pow2 * 16) as u16).to_be_bytes());
    out.extend_from_slice(&(pow2.trailing_zeros() as u16).to_be_bytes());
    out.extend_from_slice(&((num * 16 - pow2 * 16) as u16).to_be_bytes());
    let mut offset = 12 + 16 * num;
    let mut body = Vec::new();
    for (tag, sum, bytes) in &tables {
        out.extend_from_slice(&tag.to_be_bytes());
        out.extend_from_slice(&sum.to_be_bytes());
        out.extend_from_slice(&(offset as u32).to_be_bytes());
        out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        body.extend_from_slice(bytes);
        while body.len() % 4 != 0 {
            body.push(0);
        }
        offset = 12 + 16 * num + body.len();
    }
    out.extend_from_slice(&body);
    Ok(out)
}

impl Fonts {
    pub fn load(files: &[(&str, &Path)]) -> Result<Fonts, String> {
        let mut faces = HashMap::new();
        let ft_lib = freetype::Library::init().map_err(|e| e.to_string())?;
        let mut ft = HashMap::new();
        let mut sfnts = HashMap::new();
        for (family, path) in files {
            let woff = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            ft.insert(family.to_string(), ft_lib.new_memory_face(woff.clone(), 0).map_err(|e| format!("FreeType {family}: {e}"))?);
            let sfnt: &'static [u8] = Box::leak(woff_to_sfnt(&woff)?.into_boxed_slice());
            let face = ttf_parser::Face::parse(sfnt, 0).map_err(|e| format!("{family}: {e}"))?;
            faces.insert(family.to_string(), face);
            sfnts.insert(family.to_string(), sfnt);
        }
        Ok(Fonts { faces, ft, _ft_lib: ft_lib, sfnt: sfnts, round_metrics: std::env::var("SPIKE_TEXT_METRICS").as_deref() != Ok("float") })
    }

    pub(crate) fn face(&self, family: &str) -> Option<&ttf_parser::Face<'static>> {
        self.faces.get(family).or_else(|| self.faces.values().next())
    }

    pub fn measure(&self, family: &str, size: f32, text: &str) -> f32 {
        let Some(face) = self.face(family) else { return 0.0 };
        let scale = size / face.units_per_em() as f32;
        text.chars()
            .map(|ch| face.glyph_index(ch).and_then(|g| face.glyph_hor_advance(g)).unwrap_or(0) as f32 * scale)
            .sum()
    }

    /// Смещение базовой линии от y для textBaseline.
    pub(crate) fn baseline_offset(&self, face: &ttf_parser::Face, size: f32, baseline: &str) -> f32 {
        let scale = size / face.units_per_em() as f32;
        let (mut ascent, mut descent) = (face.ascender() as f32 * scale, -face.descender() as f32 * scale);
        if self.round_metrics {
            ascent = ascent.round();
            descent = descent.round();
        }
        match baseline {
            "middle" => (ascent - descent) / 2.0,
            "top" => ascent,
            "bottom" => -descent,
            _ => 0.0,
        }
    }
}

struct Outline<'a> {
    pb: &'a mut PathBuilder,
    x: f32,
    y: f32,
    s: f32,
}

impl ttf_parser::OutlineBuilder for Outline<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.pb.move_to(self.x + x * self.s, self.y - y * self.s);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.pb.line_to(self.x + x * self.s, self.y - y * self.s);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.pb.quad_to(self.x + x1 * self.s, self.y - y1 * self.s, self.x + x * self.s, self.y - y * self.s);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.pb.cubic_to(
            self.x + x1 * self.s,
            self.y - y1 * self.s,
            self.x + x2 * self.s,
            self.y - y2 * self.s,
            self.x + x * self.s,
            self.y - y * self.s,
        );
    }
    fn close(&mut self) {
        self.pb.close();
    }
}

// ---------- команды ----------

#[derive(Deserialize, Default, Clone)]
pub(crate) struct Shadow {
    pub(crate) color: [f32; 3],
    #[serde(default = "one")]
    pub(crate) alpha: f32,
    #[serde(default)]
    pub(crate) blur: f32,
}

fn one() -> f32 {
    1.0
}

#[derive(Deserialize, Default)]
pub(crate) struct Style {
    pub(crate) color: Option<[f32; 3]>,
    pub(crate) alpha: Option<f32>,
    pub(crate) opacity: Option<f32>,
    pub(crate) width: Option<f32>,
    pub(crate) shadow: Option<Shadow>,
    pub(crate) font: Option<String>,
    pub(crate) size: Option<f32>,
    pub(crate) align: Option<String>,
    pub(crate) baseline: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub(crate) enum Cmd {
    Fill {
        path: Vec<Value>,
        #[serde(flatten)]
        style: Style,
    },
    Stroke {
        path: Vec<Value>,
        #[serde(flatten)]
        style: Style,
    },
    Erase {
        path: Vec<Value>,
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
        style: Style,
    },
}

fn linear_to_srgb8(c: f32) -> u8 {
    let s = if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (s.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Цвет как `linearToCss(rgb, alpha)` в канвасе: каналы и альфа квантуются в 8 бит, opacity (globalAlpha) умножается сверху.
pub(crate) fn css_color(rgb: [f32; 3], alpha: f32, opacity: f32) -> Color {
    let a8 = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut c = Color::from_rgba8(linear_to_srgb8(rgb[0]), linear_to_srgb8(rgb[1]), linear_to_srgb8(rgb[2]), a8);
    c.apply_opacity(opacity.clamp(0.0, 1.0));
    c
}

fn paint(color: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(color);
    p.anti_alias = true;
    p
}

/// Дуга окружности кубиками, не больше четверти круга на кусок.
fn arc(pb: &mut PathBuilder, c: (f32, f32), r: f32, start: f32, sweep: f32) {
    let n = (sweep.abs() / std::f32::consts::FRAC_PI_2).ceil().max(1.0) as usize;
    let seg = sweep / n as f32;
    let k = 4.0 / 3.0 * (seg / 4.0).tan();
    let mut a = start;
    for _ in 0..n {
        let (s0, c0) = a.sin_cos();
        let (s1, c1) = (a + seg).sin_cos();
        let p0 = (c.0 + r * c0, c.1 + r * s0);
        let p3 = (c.0 + r * c1, c.1 + r * s1);
        pb.cubic_to(p0.0 - k * r * s0, p0.1 + k * r * c0, p3.0 + k * r * s1, p3.1 - k * r * c1, p3.0, p3.1);
        a += seg;
    }
}

pub(crate) fn build_path(ops: &[Value]) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    let mut cur = (0.0f32, 0.0f32);
    let mut has_point = false;
    let mut i = 0;
    let num = |j: usize| ops.get(j).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    while i < ops.len() {
        match ops[i].as_str().unwrap_or("") {
            "M" => {
                cur = (num(i + 1), num(i + 2));
                pb.move_to(cur.0, cur.1);
                has_point = true;
                i += 3;
            }
            "L" => {
                cur = (num(i + 1), num(i + 2));
                if has_point { pb.line_to(cur.0, cur.1) } else { pb.move_to(cur.0, cur.1) }
                has_point = true;
                i += 3;
            }
            "A" => {
                let (p1, p2, r) = ((num(i + 1), num(i + 2)), (num(i + 3), num(i + 4)), num(i + 5));
                if !has_point {
                    pb.move_to(p1.0, p1.1);
                    cur = p1;
                    has_point = true;
                }
                cur = arc_to(&mut pb, cur, p1, p2, r);
                i += 6;
            }
            "R" => {
                let (x, y, w, h, r) = (num(i + 1), num(i + 2), num(i + 3), num(i + 4), num(i + 5));
                round_rect(&mut pb, x, y, w, h, r);
                cur = (x, y);
                has_point = true;
                i += 6;
            }
            "Z" => {
                pb.close();
                i += 1;
            }
            _ => i += 1,
        }
    }
    pb.finish()
}

/// CanvasRenderingContext2D.arcTo: отрезок до первой точки касания и дуга до второй.
fn arc_to(pb: &mut PathBuilder, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), r: f32) -> (f32, f32) {
    let v1 = (p0.0 - p1.0, p0.1 - p1.1);
    let v2 = (p2.0 - p1.0, p2.1 - p1.1);
    let (l1, l2) = ((v1.0 * v1.0 + v1.1 * v1.1).sqrt(), (v2.0 * v2.0 + v2.1 * v2.1).sqrt());
    let cross = v1.0 * v2.1 - v1.1 * v2.0;
    if r <= 0.0 || l1 < 1e-6 || l2 < 1e-6 || cross.abs() < 1e-6 * l1 * l2 {
        pb.line_to(p1.0, p1.1);
        return p1;
    }
    let (u1, u2) = ((v1.0 / l1, v1.1 / l1), (v2.0 / l2, v2.1 / l2));
    let angle = (u1.0 * u2.0 + u1.1 * u2.1).clamp(-1.0, 1.0).acos();
    let half = angle / 2.0;
    let d = r / half.tan();
    let t1 = (p1.0 + u1.0 * d, p1.1 + u1.1 * d);
    let t2 = (p1.0 + u2.0 * d, p1.1 + u2.1 * d);
    let bis = (u1.0 + u2.0, u1.1 + u2.1);
    let bl = (bis.0 * bis.0 + bis.1 * bis.1).sqrt();
    let dist = r / half.sin();
    let c = (p1.0 + bis.0 / bl * dist, p1.1 + bis.1 / bl * dist);
    pb.line_to(t1.0, t1.1);
    let a1 = (t1.1 - c.1).atan2(t1.0 - c.0);
    let a2 = (t2.1 - c.1).atan2(t2.0 - c.0);
    let mut sweep = a2 - a1;
    while sweep > std::f32::consts::PI {
        sweep -= std::f32::consts::TAU;
    }
    while sweep < -std::f32::consts::PI {
        sweep += std::f32::consts::TAU;
    }
    arc(pb, c, r, a1, sweep);
    t2
}

fn round_rect(pb: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, r: f32) {
    let r = r.min(w.abs() / 2.0).min(h.abs() / 2.0).max(0.0);
    use std::f32::consts::{FRAC_PI_2, PI};
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    if r > 0.0 {
        arc(pb, (x + w - r, y + r), r, -FRAC_PI_2, FRAC_PI_2);
    }
    pb.line_to(x + w, y + h - r);
    if r > 0.0 {
        arc(pb, (x + w - r, y + h - r), r, 0.0, FRAC_PI_2);
    }
    pb.line_to(x + r, y + h);
    if r > 0.0 {
        arc(pb, (x + r, y + h - r), r, FRAC_PI_2, FRAC_PI_2);
    }
    pb.line_to(x, y + r);
    if r > 0.0 {
        arc(pb, (x + r, y + r), r, PI, FRAC_PI_2);
    }
    pb.close();
}

/// Размытие по Гауссу одного канала, разделимое, ядро до 3 sigma.
fn gaussian(buf: &mut [f32], w: usize, h: usize, sigma: f32) {
    let rad = (3.0 * sigma).ceil() as isize;
    let kernel: Vec<f32> = (-rad..=rad).map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let norm: f32 = kernel.iter().sum();
    let kernel: Vec<f32> = kernel.iter().map(|k| k / norm).collect();
    let mut tmp = vec![0.0f32; buf.len()];
    for y in 0..h {
        for x in 0..w {
            let mut s = 0.0;
            for (k, kv) in kernel.iter().enumerate() {
                let xx = x as isize + k as isize - rad;
                if xx >= 0 && (xx as usize) < w {
                    s += buf[y * w + xx as usize] * kv;
                }
            }
            tmp[y * w + x] = s;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut s = 0.0;
            for (k, kv) in kernel.iter().enumerate() {
                let yy = y as isize + k as isize - rad;
                if yy >= 0 && (yy as usize) < h {
                    s += tmp[yy as usize * w + x] * kv;
                }
            }
            buf[y * w + x] = s;
        }
    }
}

/// Тень как в канвасе: фигура с её альфой размывается с sigma = blur / 2, красится в цвет тени и кладётся под фигуру.
fn draw_shadow(px: &mut Pixmap, path: &tiny_skia::Path, fill_alpha: f32, shadow: &Shadow) {
    let sigma = shadow.blur / 2.0;
    if sigma <= 0.0 || shadow.alpha <= 0.0 {
        return;
    }
    let b = path.bounds();
    let pad = (3.0 * sigma).ceil() + 2.0;
    let x0 = ((b.left() - pad).floor().max(0.0)) as i32;
    let y0 = ((b.top() - pad).floor().max(0.0)) as i32;
    let x1 = ((b.right() + pad).ceil().min(px.width() as f32)) as i32;
    let y1 = ((b.bottom() + pad).ceil().min(px.height() as f32)) as i32;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let Some(mut mask) = Pixmap::new(w as u32, h as u32) else { return };
    let mut white = Color::WHITE;
    white.set_alpha(fill_alpha);
    mask.fill_path(path, &paint(white), FillRule::Winding, Transform::from_translate(-x0 as f32, -y0 as f32), None);
    let mut a: Vec<f32> = mask.pixels().iter().map(|p| p.alpha() as f32 / 255.0).collect();
    gaussian(&mut a, w, h, sigma);
    let sc = css_color(shadow.color, shadow.alpha, 1.0);
    let (r, g, bl) = (sc.red(), sc.green(), sc.blue());
    let Some(mut layer) = Pixmap::new(w as u32, h as u32) else { return };
    for (dst, &v) in layer.pixels_mut().iter_mut().zip(&a) {
        let alpha = (v * sc.alpha()).clamp(0.0, 1.0);
        let pa = (alpha * 255.0).round() as u8;
        let pm = |c: f32| ((c * alpha) * 255.0).round().min(pa as f32) as u8;
        *dst = tiny_skia::PremultipliedColorU8::from_rgba(pm(r), pm(g), pm(bl), pa).unwrap();
    }
    px.draw_pixmap(x0, y0, layer.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
}

/// Растеризует список команд (JSON-массив из `__draw`) в прозрачный холст w x h.
pub fn render(list_json: &str, w: u32, h: u32, fonts: &Fonts) -> Result<Pixmap, String> {
    let cmds: Vec<Cmd> = serde_json::from_str(list_json).map_err(|e| e.to_string())?;
    let mut px = Pixmap::new(w, h).ok_or("пустой холст")?;
    let id = Transform::identity();
    for cmd in cmds {
        match cmd {
            Cmd::Fill { path, style } => {
                let Some(path) = build_path(&path) else { continue };
                let alpha = style.alpha.unwrap_or(1.0);
                let opacity = style.opacity.unwrap_or(1.0);
                let color = css_color(style.color.unwrap_or([0.0; 3]), alpha, opacity);
                if let Some(shadow) = &style.shadow {
                    draw_shadow(&mut px, &path, color.alpha(), shadow);
                }
                px.fill_path(&path, &paint(color), FillRule::Winding, id, None);
            }
            Cmd::Stroke { path, style } => {
                let Some(path) = build_path(&path) else { continue };
                let color = css_color(style.color.unwrap_or([0.0; 3]), style.alpha.unwrap_or(1.0), style.opacity.unwrap_or(1.0));
                let stroke = Stroke { width: style.width.unwrap_or(1.0), line_cap: LineCap::Butt, ..Stroke::default() };
                px.stroke_path(&path, &paint(color), &stroke, id, None);
            }
            Cmd::Erase { path, x0, y0, x1, y1, from, to } => {
                let Some(path) = build_path(&path) else { continue };
                let mut c0 = Color::BLACK;
                c0.set_alpha(from.clamp(0.0, 1.0));
                let mut c1 = Color::BLACK;
                c1.set_alpha(to.clamp(0.0, 1.0));
                let Some(shader) = LinearGradient::new(
                    Point::from_xy(x0, y0),
                    Point::from_xy(x1, y1),
                    vec![GradientStop::new(0.0, c0), GradientStop::new(1.0, c1)],
                    SpreadMode::Pad,
                    id,
                ) else {
                    continue;
                };
                let p = Paint { shader, blend_mode: BlendMode::DestinationOut, anti_alias: true, ..Paint::default() };
                px.fill_path(&path, &p, FillRule::Winding, id, None);
            }
            Cmd::Text { text, x, y, style } => {
                let family = style.font.as_deref().unwrap_or("JetBrains Mono");
                let Some(face) = fonts.face(family) else { continue };
                let size = style.size.unwrap_or(16.0);
                let scale = size / face.units_per_em() as f32;
                let width = fonts.measure(family, size, &text);
                let mut cx = match style.align.as_deref() {
                    Some("center") => x - width / 2.0,
                    Some("right") => x - width,
                    _ => x,
                };
                let by = y + fonts.baseline_offset(face, size, style.baseline.as_deref().unwrap_or("alphabetic"));
                let color = css_color(style.color.unwrap_or([0.0; 3]), style.alpha.unwrap_or(1.0), style.opacity.unwrap_or(1.0));
                let mut pb = PathBuilder::new();
                for ch in text.chars() {
                    let Some(gid) = face.glyph_index(ch) else { continue };
                    face.outline_glyph(gid, &mut Outline { pb: &mut pb, x: cx, y: by, s: scale });
                    cx += face.glyph_hor_advance(gid).unwrap_or(0) as f32 * scale;
                }
                if let Some(path) = pb.finish() {
                    px.fill_path(&path, &paint(color), FillRule::Winding, id, None);
                }
            }
        }
    }
    let _ = Shader::SolidColor(Color::BLACK);
    Ok(px)
}

/// RGBA8 без премультипликации, как `getImageData`.
pub fn straight_rgba(px: &Pixmap) -> Vec<u8> {
    px.pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

// ---------- точное покрытие (zeno) ----------
//
// tiny-skia считает сглаживание суперсэмплингом с шагом 1/4 пикселя, а Canvas в WebKit даёт точную площадь покрытия.
// Здесь покрытие считает zeno (точная площадь), а смешивание сделано вручную, как в 8-битном холсте канваса:
// после каждой команды значения премультиплицированы и округлены до байта.

/// Холст: RGBA8 с премультипликацией.
struct Canvas {
    w: usize,
    h: usize,
    px: Vec<[u8; 4]>,
}

fn to_zeno(path: &tiny_skia::Path) -> Vec<zeno::Command> {
    use tiny_skia::PathSegment as S;
    use zeno::Command as C;
    // Skia (а с ним Canvas в WebKit) сглаживает по вертикали четырьмя подстроками, а по горизонтали точно.
    // Привязка y к четвертям пикселя даёт то же покрытие у горизонтальных краёв; SPIKE_YSNAP=0 выключает.
    let snap = flags().ysnap;
    let p = |pt: Point| zeno::Point::new(pt.x, if snap { (pt.y * 4.0).round() / 4.0 } else { pt.y });
    path.segments()
        .map(|s| match s {
            S::MoveTo(a) => C::MoveTo(p(a)),
            S::LineTo(a) => C::LineTo(p(a)),
            S::QuadTo(a, b) => C::QuadTo(p(a), p(b)),
            S::CubicTo(a, b, c) => C::CurveTo(p(a), p(b), p(c)),
            S::Close => C::Close,
        })
        .collect()
}

/// Покрытие пути: маска и её левый верхний угол.
fn coverage(path: &tiny_skia::Path, stroke: Option<f32>) -> (Vec<u8>, zeno::Placement) {
    let cmds = to_zeno(path);
    let mut stroke_style = zeno::Stroke::new(stroke.unwrap_or(1.0));
    stroke_style.cap(zeno::Cap::Butt);
    let mut mask = zeno::Mask::new(&cmds);
    if stroke.is_some() {
        mask.style(stroke_style);
    }
    mask.render()
}

impl Canvas {
    fn new(w: u32, h: u32) -> Canvas {
        Canvas { w: w as usize, h: h as usize, px: vec![[0; 4]; (w * h) as usize] }
    }

    /// source-over: цвет `rgba` (без премультипликации, 0..1) с покрытием маски.
    fn blend_mask(&mut self, mask: &[u8], pl: zeno::Placement, mut src: impl FnMut(usize, usize) -> [f32; 4], mut cov: impl FnMut(usize) -> f32) {
        for my in 0..pl.height as usize {
            let y = pl.top + my as i32;
            if y < 0 || y as usize >= self.h {
                continue;
            }
            for mx in 0..pl.width as usize {
                let x = pl.left + mx as i32;
                if x < 0 || x as usize >= self.w {
                    continue;
                }
                let i = my * pl.width as usize + mx;
                let c = mask[i] as f32 / 255.0 * cov(i);
                if c <= 0.0 {
                    continue;
                }
                let s = src(x as usize, y as usize);
                let a = s[3] * c;
                let d = &mut self.px[y as usize * self.w + x as usize];
                for k in 0..3 {
                    d[k] = (s[k] * a * 255.0 + d[k] as f32 * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
                }
                d[3] = (a * 255.0 + d[3] as f32 * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    fn fill(&mut self, path: &tiny_skia::Path, color: Color, stroke: Option<f32>) {
        let (mask, pl) = coverage(path, stroke);
        let s = [color.red(), color.green(), color.blue(), color.alpha()];
        self.blend_mask(&mask, pl, |_, _| s, |_| 1.0);
    }

    fn erase(&mut self, path: &tiny_skia::Path, g: (f32, f32, f32, f32, f32, f32)) {
        let (x0, y0, x1, y1, from, to) = g;
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        let (mask, pl) = coverage(path, None);
        for my in 0..pl.height as usize {
            let y = pl.top + my as i32;
            if y < 0 || y as usize >= self.h {
                continue;
            }
            for mx in 0..pl.width as usize {
                let x = pl.left + mx as i32;
                if x < 0 || x as usize >= self.w {
                    continue;
                }
                let c = mask[my * pl.width as usize + mx] as f32 / 255.0;
                if c <= 0.0 {
                    continue;
                }
                let t = (((x as f32 + 0.5 - x0) * dx + (y as f32 + 0.5 - y0) * dy) / len2).clamp(0.0, 1.0);
                // Альфа градиента квантуется в байт, как цвет стопов в канвасе.
                let ga = ((from + (to - from) * t) * 255.0).round() / 255.0;
                let k = 1.0 - ga * c;
                let d = &mut self.px[y as usize * self.w + x as usize];
                for v in d.iter_mut() {
                    *v = (*v as f32 * k).round() as u8;
                }
            }
        }
    }

    fn shadow(&mut self, path: &tiny_skia::Path, fill_alpha: f32, shadow: &Shadow) {
        let sigma = shadow.blur / 2.0;
        if sigma <= 0.0 || shadow.alpha <= 0.0 {
            return;
        }
        let (mask, pl) = coverage(path, None);
        let pad = (3.0 * sigma).ceil() as i32 + 2;
        let (w, h) = (pl.width as usize + 2 * pad as usize, pl.height as usize + 2 * pad as usize);
        let mut a = vec![0.0f32; w * h];
        for y in 0..pl.height as usize {
            for x in 0..pl.width as usize {
                a[(y + pad as usize) * w + x + pad as usize] = mask[y * pl.width as usize + x] as f32 / 255.0 * fill_alpha;
            }
        }
        if flags().gauss {
            gaussian(&mut a, w, h, sigma);
        } else {
            box3(&mut a, w, h, sigma);
        }
        let sc = css_color(shadow.color, shadow.alpha, 1.0);
        let s = [sc.red(), sc.green(), sc.blue(), sc.alpha()];
        let full = vec![255u8; w * h];
        let place = zeno::Placement { left: pl.left - pad, top: pl.top - pad, width: w as u32, height: h as u32 };
        self.blend_mask(&full, place, |_, _| s, |i| a[i]);
    }

    /// Текст через FreeType: хинтинг slight (как hintstyle=1 в fontconfig), серое сглаживание,
    /// база на целом пикселе, начало глифа с шагом 1/4 пикселя по x (субпиксельное позиционирование Skia).
    fn text_freetype(&mut self, ft: &freetype::Face, text: &str, x: f32, baseline: f32, size: f32, color: Color) {
        use freetype::face::LoadFlag;
        if ft.set_char_size((size * 64.0).round() as isize, 0, 72, 72).is_err() {
            return;
        }
        // Без поправки гаммы глифы FreeType совпадают с Chromium; к WebKitGTK ближе SPIKE_TEXT_GAMMA=1.8.
        let gamma = flags().text_gamma;
        let s = [color.red(), color.green(), color.blue(), color.alpha()];
        let mut cx = x;
        for ch in text.chars() {
            let Some(gid) = ft.get_char_index(ch as usize) else { continue };
            let ix = cx.floor();
            let frac = ((cx - ix) * 4.0).round() / 4.0;
            let mut m = freetype::Matrix { xx: 0x10000, xy: 0, yx: 0, yy: 0x10000 };
            let outline_mode = flags().text_mode == "ftoutline";
            let mut d = freetype::Vector { x: if outline_mode { 0 } else { (frac * 64.0) as _ }, y: 0 };
            ft.set_transform(&mut m, &mut d);
            if ft.load_glyph(gid, LoadFlag::TARGET_LIGHT).is_err() {
                continue;
            }
            let slot = ft.glyph();
            // SPIKE_TEXT=ftoutline: хинтованный контур из FreeType, растеризация своим способом (как делает Skia).
            if flags().text_mode == "ftoutline" {
                if let Some(outline) = slot.outline() {
                    let ox = ix + frac;
                    let pt = |v: &freetype::Vector| (ox + v.x as f32 / 64.0, baseline - v.y as f32 / 64.0);
                    let mut pb = PathBuilder::new();
                    for contour in outline.contours_iter() {
                        let (sx, sy) = pt(contour.start());
                        pb.move_to(sx, sy);
                        for curve in contour {
                            match curve {
                                freetype::outline::Curve::Line(a) => {
                                    let a = pt(&a);
                                    pb.line_to(a.0, a.1)
                                }
                                freetype::outline::Curve::Bezier2(a, b) => {
                                    let (a, b) = (pt(&a), pt(&b));
                                    pb.quad_to(a.0, a.1, b.0, b.1)
                                }
                                freetype::outline::Curve::Bezier3(a, b, c) => {
                                    let (a, b, c) = (pt(&a), pt(&b), pt(&c));
                                    pb.cubic_to(a.0, a.1, b.0, b.1, c.0, c.1)
                                }
                            }
                        }
                        pb.close();
                    }
                    if let Some(path) = pb.finish() {
                        let (mask, pl) = coverage(&path, None);
                        self.blend_mask(&mask, pl, |_, _| s, |i| {
                            let c = mask[i] as f32 / 255.0;
                            if gamma == 1.0 || c <= 0.0 { 1.0 } else { c.powf(1.0 / gamma) / c }
                        });
                    }
                }
                cx += slot.linear_hori_advance() as f32 / 65536.0;
                continue;
            }
            if slot.render_glyph(freetype::RenderMode::Normal).is_err() {
                continue;
            }
            let bmp = slot.bitmap();
            let (bw, bh, pitch) = (bmp.width() as usize, bmp.rows() as usize, bmp.pitch() as usize);
            let mut mask = vec![0u8; bw * bh];
            for row in 0..bh {
                mask[row * bw..row * bw + bw].copy_from_slice(&bmp.buffer()[row * pitch..row * pitch + bw]);
            }
            let mut pl = zeno::Placement { left: ix as i32 + slot.bitmap_left(), top: baseline as i32 - slot.bitmap_top(), width: bw as u32, height: bh as u32 };
            // Эксперимент SPIKE_TEXT_LCDFILTER=1: горизонтальный фильтр FreeType по умолчанию [8, 77, 86, 77, 8] / 256.
            let mask = if flags().lcd_filter {
                const K: [u32; 5] = [8, 77, 86, 77, 8];
                let nw = bw + 4;
                let mut out = vec![0u8; nw * bh];
                for row in 0..bh {
                    for x in 0..nw {
                        let mut acc = 0u32;
                        for (k, kv) in K.iter().enumerate() {
                            let sx = x as isize + k as isize - 4;
                            if sx >= 0 && (sx as usize) < bw {
                                acc += mask[row * bw + sx as usize] as u32 * kv;
                            }
                        }
                        out[row * nw + x] = (acc / 256).min(255) as u8;
                    }
                }
                pl.left -= 2;
                pl.width = nw as u32;
                out
            } else {
                mask
            };
            self.blend_mask(&mask, pl, |_, _| s, |i| {
                let c = mask[i] as f32 / 255.0;
                if gamma == 1.0 || c <= 0.0 { 1.0 } else { c.powf(1.0 / gamma) / c }
            });
            // Линейная (нехинтованная) ширина, как measureText.
            cx += slot.linear_hori_advance() as f32 / 65536.0;
        }
    }

    fn straight(&self) -> Vec<u8> {
        self.px
            .iter()
            .flat_map(|p| {
                if p[3] == 0 {
                    return [0, 0, 0, 0];
                }
                let un = |c: u8| ((c as f32 * 255.0 / p[3] as f32).round()).min(255.0) as u8;
                [un(p[0]), un(p[1]), un(p[2]), p[3]]
            })
            .collect()
    }
}

/// Три прохода box-размытия вместо Гаусса (как feGaussianBlur в спецификации и Skia на CPU): O(1) на пиксель.
fn box3(buf: &mut [f32], w: usize, h: usize, sigma: f32) {
    let d = (sigma * 3.0 * (2.0 * std::f32::consts::PI).sqrt() / 4.0 + 0.5).floor().max(1.0) as usize;
    // Нечётное d: три одинаковых центрированных окна; чётное: два со сдвигом и одно d+1.
    let passes: [(usize, isize); 3] = if d % 2 == 1 {
        let r = (d / 2) as isize;
        [(d, r), (d, r), (d, r)]
    } else {
        let r = (d / 2) as isize;
        [(d, r), (d, r - 1), (d + 1, r)]
    };
    let mut tmp = vec![0.0f32; buf.len()];
    for &(size, left) in &passes {
        box_pass(buf, &mut tmp, w, h, size, left, true);
        box_pass(&tmp, buf, w, h, size, left, false);
    }
}

/// Одно окно шириной `size`, которое начинается за `left` пикселей до текущего, по строкам или столбцам.
fn box_pass(src: &[f32], dst: &mut [f32], w: usize, h: usize, size: usize, left: isize, rows: bool) {
    let (n, lines) = if rows { (w, h) } else { (h, w) };
    let at = |line: usize, i: usize| if rows { line * w + i } else { i * w + line };
    let inv = 1.0 / size as f32;
    for line in 0..lines {
        let mut sum = 0.0f32;
        let get = |i: isize| if i >= 0 && (i as usize) < n { src[at(line, i as usize)] } else { 0.0 };
        for k in 0..size as isize {
            sum += get(k - left);
        }
        for i in 0..n {
            dst[at(line, i)] = sum * inv;
            let i = i as isize;
            sum += get(i + size as isize - left) - get(i - left);
        }
    }
}

/// То же, что `render`, но с точным покрытием и ручным смешиванием. Возвращает RGBA8 без премультипликации.
pub fn render_analytic(list_json: &str, w: u32, h: u32, fonts: &Fonts) -> Result<Vec<u8>, String> {
    let cmds: Vec<Cmd> = serde_json::from_str(list_json).map_err(|e| e.to_string())?;
    let mut canvas = Canvas::new(w, h);
    for cmd in cmds {
        match cmd {
            Cmd::Fill { path, style } => {
                let Some(path) = build_path(&path) else { continue };
                let color = css_color(style.color.unwrap_or([0.0; 3]), style.alpha.unwrap_or(1.0), style.opacity.unwrap_or(1.0));
                if let Some(shadow) = &style.shadow {
                    // SPIKE_NOSHADOW=1 только для замера: сколько времени уходит на тени.
                    if !flags().no_shadow {
                        canvas.shadow(&path, color.alpha(), shadow);
                    }
                }
                canvas.fill(&path, color, None);
            }
            Cmd::Stroke { path, style } => {
                let Some(path) = build_path(&path) else { continue };
                let color = css_color(style.color.unwrap_or([0.0; 3]), style.alpha.unwrap_or(1.0), style.opacity.unwrap_or(1.0));
                canvas.fill(&path, color, Some(style.width.unwrap_or(1.0)));
            }
            Cmd::Erase { path, x0, y0, x1, y1, from, to } => {
                let Some(path) = build_path(&path) else { continue };
                canvas.erase(&path, (x0, y0, x1, y1, from, to));
            }
            Cmd::Text { text, x, y, style } => {
                let family = style.font.as_deref().unwrap_or("JetBrains Mono");
                let Some(face) = fonts.face(family) else { continue };
                let size = style.size.unwrap_or(16.0);
                let scale = size / face.units_per_em() as f32;
                let width = fonts.measure(family, size, &text);
                let mut cx = match style.align.as_deref() {
                    Some("center") => x - width / 2.0,
                    Some("right") => x - width,
                    _ => x,
                };
                let mut by = y + fonts.baseline_offset(face, size, style.baseline.as_deref().unwrap_or("alphabetic"));
                let color = css_color(style.color.unwrap_or([0.0; 3]), style.alpha.unwrap_or(1.0), style.opacity.unwrap_or(1.0));
                // Эксперимент: SPIKE_TEXT_SNAP=x|xy ставит начало глифа (и базовую линию) на целый пиксель.
                let snap = flags().text_snap.clone();
                if snap.contains('y') {
                    by = by.round();
                }
                if flags().text_mode != "outline" {
                    if let Some(ft) = fonts.ft.get(family).or_else(|| fonts.ft.values().next()) {
                        // Базовая линия вниз до целого пикселя, как в Chromium; WebKitGTK округляет (SPIKE_TEXT_BASELINE=round).
                        let base = if std::env::var("SPIKE_TEXT_BASELINE").as_deref() == Ok("round") { by.round() } else { by.floor() };
                        canvas.text_freetype(ft, &text, cx, base, size, color);
                        continue;
                    }
                }
                let mut pb = PathBuilder::new();
                for ch in text.chars() {
                    let Some(gid) = face.glyph_index(ch) else { continue };
                    let gx = if snap.contains('x') { cx.round() } else { cx };
                    face.outline_glyph(gid, &mut Outline { pb: &mut pb, x: gx, y: by, s: scale });
                    cx += face.glyph_hor_advance(gid).unwrap_or(0) as f32 * scale;
                }
                if let Some(path) = pb.finish() {
                    // Эксперимент: SPIKE_TEXT_GAMMA усиливает покрытие глифов, как маски текста в FreeType/Skia.
                    let gamma = flags().text_gamma;
                    let (mask, pl) = coverage(&path, None);
                    let s = [color.red(), color.green(), color.blue(), color.alpha()];
                    canvas.blend_mask(&mask, pl, |_, _| s, |i| if gamma == 1.0 { 1.0 } else {
                        let c = mask[i] as f32 / 255.0;
                        if c > 0.0 { c.powf(1.0 / gamma) / c } else { 0.0 }
                    });
                }
            }
        }
    }
    Ok(canvas.straight())
}
