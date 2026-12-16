//! 2D-слои модов на GPU через vello: список команд -> сцена -> текстура Rgba8Unorm (sRGB без премультипликации).
//! Тени скруглённых прямоугольников — аналитическое размытие vello за один проход; тени других фигур
//! пока заменяются размытым прямоугольником их границ.

use std::sync::Arc;

use loopviz_mods::drawlist::{self as dl, DrawList, GradientKind, Item, Paint, Rgba};
use loopviz_mods::fonts::Fonts;
use vello::kurbo::{Affine, Cap, Join, RoundedRect, Shape, Stroke};
use vello::peniko::{BlendMode, Blob, Brush, Color, Compose, Fill, FontData, Gradient, ImageAlphaType, ImageBrush, ImageData, ImageFormat, Mix};
use vello::{AaConfig, Glyph, RenderParams, Renderer, RendererOptions, Scene};

pub struct Painter {
    renderer: Renderer,
    scene: Scene,
    fonts: Vec<FontData>,
}

fn color(c: Rgba) -> Color {
    Color::new(c)
}

fn brush(p: &Paint) -> Brush {
    match p {
        Paint::Solid(c) => Brush::Solid(color(*c)),
        Paint::Gradient(g) => {
            let stops: Vec<(f32, Color)> = g.stops.iter().map(|(o, c)| (*o, color(*c))).collect();
            let grad = match g.kind {
                GradientKind::Linear { p0, p1 } => Gradient::new_linear(p0, p1),
                GradientKind::Radial { center, radius } => Gradient::new_radial(center, radius as f32),
            };
            Brush::Gradient(grad.with_stops(stops.as_slice()))
        }
    }
}

fn stroke_style(width: f32, cap: dl::Cap, join: dl::Join) -> Stroke {
    let cap = match cap {
        dl::Cap::Butt => Cap::Butt,
        dl::Cap::Round => Cap::Round,
        dl::Cap::Square => Cap::Square,
    };
    let join = match join {
        dl::Join::Miter => Join::Miter,
        dl::Join::Round => Join::Round,
        dl::Join::Bevel => Join::Bevel,
    };
    Stroke::new(width as f64).with_caps(cap).with_join(join)
}

/// Свечение линии без прохода размытия: стопка всё более широких и прозрачных обводок с гауссовыми весами.
/// Размытая линия толщиной w примерно равна сумме таких обводок; на GPU это несколько дешёвых проходов vello.
const GLOW_LAYERS: usize = 6;

impl Painter {
    pub fn new(device: &wgpu::Device, fonts: &Fonts) -> Result<Painter, String> {
        let renderer = Renderer::new(device, RendererOptions::default()).map_err(|e| e.to_string())?;
        let fonts = fonts
            .faces
            .iter()
            .map(|f| {
                let data: Arc<dyn AsRef<[u8]> + Send + Sync> = f.data.clone();
                FontData::new(Blob::new(data), 0)
            })
            .collect();
        Ok(Painter { renderer, scene: Scene::new(), fonts })
    }

    fn build(&mut self, list: &DrawList) {
        let scene = &mut self.scene;
        scene.reset();
        let id = Affine::IDENTITY;
        for item in &list.items {
            match item {
                Item::Fill { path, paint, shadow, rrect } => {
                    if let Some(s) = shadow {
                        let r = rrect.unwrap_or_else(|| RoundedRect::from_rect(path.bounding_box(), 0.0));
                        let radius = r.radii().top_left;
                        scene.draw_blurred_rounded_rect(id, r.rect(), color(s.color), radius, s.sigma as f64);
                    }
                    scene.fill(Fill::NonZero, id, &brush(paint), None, path);
                }
                Item::Stroke { path, color: c, width, cap, join, glow } => {
                    if let Some(g) = glow {
                        for k in (1..=GLOW_LAYERS).rev() {
                            let spread = g.sigma * 2.5 * k as f32 / GLOW_LAYERS as f32;
                            let weight = (-(k as f32 / GLOW_LAYERS as f32).powi(2) * 2.0).exp() / GLOW_LAYERS as f32 * 2.2;
                            let mut gc = g.color;
                            gc[3] *= weight;
                            scene.stroke(&stroke_style(width + 2.0 * spread, dl::Cap::Round, dl::Join::Round), id, color(gc), None, path);
                        }
                    }
                    scene.stroke(&stroke_style(*width, *cap, *join), id, color(*c), None, path);
                }
                Item::Image { image, rect, opacity } => {
                    let data: Arc<dyn AsRef<[u8]> + Send + Sync> = image.rgba.clone();
                    let img = ImageData { data: Blob::new(data), format: ImageFormat::Rgba8, alpha_type: ImageAlphaType::Alpha, width: image.width, height: image.height };
                    let sx = rect.width() / image.width.max(1) as f64;
                    let sy = rect.height() / image.height.max(1) as f64;
                    let t = Affine::translate((rect.x0, rect.y0)) * Affine::scale_non_uniform(sx, sy);
                    scene.draw_image(&ImageBrush::new(img).with_alpha(*opacity), t);
                }
                Item::PushClip { path } => scene.push_clip_layer(Fill::NonZero, id, path),
                Item::PopClip => scene.pop_layer(),
                Item::Erase { path, p0, p1, from, to } => {
                    let grad = Gradient::new_linear(*p0, *p1).with_stops([Color::new([0.0, 0.0, 0.0, *from]), Color::new([0.0, 0.0, 0.0, *to])].as_slice());
                    scene.push_layer(Fill::NonZero, BlendMode::new(Mix::Normal, Compose::DestOut), 1.0, id, path);
                    scene.fill(Fill::NonZero, id, &grad, None, path);
                    scene.pop_layer();
                }
                Item::Glyphs { face, size, color: c, glyphs } => {
                    let Some(font) = self.fonts.get(*face as usize) else { continue };
                    scene
                        .draw_glyphs(font)
                        .font_size(*size)
                        .hint(true)
                        .brush(color(*c))
                        .draw(Fill::NonZero, glyphs.iter().map(|&(gid, x, y)| Glyph { id: gid as u32, x, y }));
                }
            }
        }
    }

    /// Рисует список в текстуру (формат Rgba8Unorm с STORAGE_BINDING). Отправляет работу в очередь сам.
    pub fn render(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, list: &DrawList, view: &wgpu::TextureView, w: u32, h: u32) -> Result<(), String> {
        self.build(list);
        self.renderer
            .render_to_texture(device, queue, &self.scene, view, &RenderParams { base_color: Color::TRANSPARENT, width: w, height: h, antialiasing_method: AaConfig::Area })
            .map_err(|e| e.to_string())
    }
}
