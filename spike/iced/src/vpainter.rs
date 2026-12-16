//! `Painter` модов v2 на GPU через vello: список команд мода -> сцена vello -> текстура на том же wgpu-устройстве.
//! Это вариант для продукта: CPU-растеризация в `painter.rs` остаётся эталонной и запасной.
//!
//! Тени скруглённых прямоугольников (ноты в пиано-ролле) рисуются примитивом `draw_blurred_rounded_rect`:
//! аналитическое размытие за один проход, без отдельной текстуры и свёртки. Стирание краёв — слой с Compose::DestOut.

use std::sync::Arc;

use iced::wgpu;
use serde_json::Value;
use vello::kurbo::{Affine, BezPath, Cap, Rect, Stroke};
use vello::peniko::{BlendMode, Blob, Color, Compose, Fill, FontData, Gradient, Mix};
use vello::{AaConfig, Glyph, RenderParams, Renderer, RendererOptions, Scene};

use crate::painter::{build_path, css_color, Cmd, Fonts};

pub struct VPainter {
    renderer: Renderer,
    scene: Scene,
    fonts: Arc<Fonts>,
    font_data: std::collections::HashMap<String, FontData>,
    /// Тени у фигур, которые не скруглённый прямоугольник: в спайке не рисуются, только считаются.
    pub skipped_shadows: usize,
}

fn kcolor(c: tiny_skia::Color) -> Color {
    Color::new([c.red(), c.green(), c.blue(), c.alpha()])
}

fn to_bez(path: &tiny_skia::Path) -> BezPath {
    use tiny_skia::PathSegment as S;
    let mut b = BezPath::new();
    let p = |pt: tiny_skia::Point| (pt.x as f64, pt.y as f64);
    for seg in path.segments() {
        match seg {
            S::MoveTo(a) => b.move_to(p(a)),
            S::LineTo(a) => b.line_to(p(a)),
            S::QuadTo(a, c) => b.quad_to(p(a), p(c)),
            S::CubicTo(a, c, d) => b.curve_to(p(a), p(c), p(d)),
            S::Close => b.close_path(),
        }
    }
    b
}

/// Если путь — ровно один roundRect, вернуть его (для быстрой тени).
fn as_round_rect(ops: &[Value]) -> Option<(f64, f64, f64, f64, f64)> {
    if ops.len() == 6 && ops[0].as_str() == Some("R") {
        let n = |i: usize| ops[i].as_f64().unwrap_or(0.0);
        return Some((n(1), n(2), n(3), n(4), n(5)));
    }
    None
}

impl VPainter {
    pub fn new(device: &wgpu::Device, fonts: Arc<Fonts>) -> Result<VPainter, String> {
        let renderer = Renderer::new(device, RendererOptions::default()).map_err(|e| e.to_string())?;
        let font_data = fonts
            .sfnt
            .iter()
            .map(|(name, bytes)| (name.clone(), FontData::new(Blob::new(Arc::new(bytes.to_vec())), 0)))
            .collect();
        Ok(VPainter { renderer, scene: Scene::new(), fonts, font_data, skipped_shadows: 0 })
    }

    /// Собирает сцену из списка команд (CPU-часть).
    pub fn build(&mut self, list_json: &str) -> Result<(), String> {
        let cmds: Vec<Cmd> = serde_json::from_str(list_json).map_err(|e| e.to_string())?;
        let scene = &mut self.scene;
        scene.reset();
        let id = Affine::IDENTITY;
        for cmd in cmds {
            match cmd {
                Cmd::Fill { path, style } => {
                    let color = css_color(style.color.unwrap_or([0.0; 3]), style.alpha.unwrap_or(1.0), style.opacity.unwrap_or(1.0));
                    if let Some(shadow) = &style.shadow {
                        if shadow.blur > 0.0 && shadow.alpha > 0.0 {
                            match as_round_rect(&path) {
                                Some((x, y, w, h, r)) => {
                                    // Тень канваса: цвет тени, альфа тени умножена на альфу фигуры, sigma = blur / 2.
                                    let sc = css_color(shadow.color, shadow.alpha, 1.0);
                                    let c = kcolor(sc).multiply_alpha(color.alpha());
                                    let r = r.min(w / 2.0).min(h / 2.0);
                                    scene.draw_blurred_rounded_rect(id, Rect::new(x, y, x + w, y + h), c, r, (shadow.blur / 2.0) as f64);
                                }
                                None => self.skipped_shadows += 1,
                            }
                        }
                    }
                    let Some(p) = build_path(&path) else { continue };
                    scene.fill(Fill::NonZero, id, kcolor(color), None, &to_bez(&p));
                }
                Cmd::Stroke { path, style } => {
                    let Some(p) = build_path(&path) else { continue };
                    let color = css_color(style.color.unwrap_or([0.0; 3]), style.alpha.unwrap_or(1.0), style.opacity.unwrap_or(1.0));
                    let stroke = Stroke::new(style.width.unwrap_or(1.0) as f64).with_caps(Cap::Butt);
                    scene.stroke(&stroke, id, kcolor(color), None, &to_bez(&p));
                }
                Cmd::Erase { path, x0, y0, x1, y1, from, to } => {
                    let Some(p) = build_path(&path) else { continue };
                    let shape = to_bez(&p);
                    let grad = Gradient::new_linear((x0 as f64, y0 as f64), (x1 as f64, y1 as f64))
                        .with_stops([Color::new([0.0, 0.0, 0.0, from]), Color::new([0.0, 0.0, 0.0, to])].as_slice());
                    scene.push_layer(Fill::NonZero, BlendMode::new(Mix::Normal, Compose::DestOut), 1.0, id, &shape);
                    scene.fill(Fill::NonZero, id, &grad, None, &shape);
                    scene.pop_layer();
                }
                Cmd::Text { text, x, y, style } => {
                    let family = style.font.clone().unwrap_or_else(|| "JetBrains Mono".into());
                    let Some(face) = self.fonts.face(&family) else { continue };
                    let Some(font) = self.font_data.get(&family).or_else(|| self.font_data.values().next()) else { continue };
                    let size = style.size.unwrap_or(16.0);
                    let scale = size / face.units_per_em() as f32;
                    let width = self.fonts.measure(&family, size, &text);
                    let mut cx = match style.align.as_deref() {
                        Some("center") => x - width / 2.0,
                        Some("right") => x - width,
                        _ => x,
                    };
                    let by = (y + self.fonts.baseline_offset(face, size, style.baseline.as_deref().unwrap_or("alphabetic"))).floor();
                    let color = css_color(style.color.unwrap_or([0.0; 3]), style.alpha.unwrap_or(1.0), style.opacity.unwrap_or(1.0));
                    let glyphs: Vec<Glyph> = text
                        .chars()
                        .filter_map(|ch| {
                            let gid = face.glyph_index(ch)?;
                            let g = Glyph { id: gid.0 as u32, x: cx, y: by };
                            cx += face.glyph_hor_advance(gid).unwrap_or(0) as f32 * scale;
                            Some(g)
                        })
                        .collect();
                    scene.draw_glyphs(font).font_size(size).hint(std::env::var("SPIKE_VELLO_HINT").as_deref() != Ok("0")).brush(kcolor(color)).draw(Fill::NonZero, glyphs.into_iter());
                }
            }
        }
        Ok(())
    }

    /// Рисует собранную сцену в текстуру (GPU-часть). Текстура: Rgba8Unorm с STORAGE_BINDING.
    pub fn render(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, view: &wgpu::TextureView, w: u32, h: u32) -> Result<(), String> {
        self.renderer
            .render_to_texture(
                device,
                queue,
                &self.scene,
                view,
                &RenderParams { base_color: Color::TRANSPARENT, width: w, height: h, antialiasing_method: AaConfig::Area },
            )
            .map_err(|e| e.to_string())
    }
}

/// Текстура-цель для vello и чтение её в RGBA8 (без премультипликации, как пишет vello).
pub struct Target {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    w: u32,
    h: u32,
}

impl Target {
    pub fn new(device: &wgpu::Device, w: u32, h: u32) -> Target {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vello target"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        Target { texture, view, w, h }
    }

    pub fn read(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<u8> {
        read_rgba8(device, queue, &self.texture, self.w, self.h)
    }
}

/// Чтение RGBA8-текстуры в память (строки сверху вниз).
pub fn read_rgba8(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture, w: u32, h: u32) -> Vec<u8> {
    {
        let row = (w * 4).div_ceil(256) * 256;
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        queue.submit([enc.finish()]);
        let slice = buf.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = slice.get_mapped_range();
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            out.extend_from_slice(&data[y * row as usize..y * row as usize + w as usize * 4]);
        }
        out
    }
}
