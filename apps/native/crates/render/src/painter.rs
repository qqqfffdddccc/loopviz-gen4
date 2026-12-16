//! 2D-слои модов на GPU через vello: список команд -> сцена -> текстура Rgba8Unorm (sRGB без премультипликации).
//! Тени скруглённых прямоугольников — аналитическое размытие vello за один проход; тени других фигур
//! пока заменяются размытым прямоугольником их границ.

use std::sync::Arc;

use loopviz_mods::drawlist::{DrawList, Item, Rgba};
use loopviz_mods::fonts::Fonts;
use vello::kurbo::{Affine, Cap, RoundedRect, Shape, Stroke};
use vello::peniko::{BlendMode, Blob, Color, Compose, Fill, FontData, Gradient, Mix};
use vello::{AaConfig, Glyph, RenderParams, Renderer, RendererOptions, Scene};

pub struct Painter {
    renderer: Renderer,
    scene: Scene,
    fonts: Vec<FontData>,
}

fn color(c: Rgba) -> Color {
    Color::new(c)
}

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
                Item::Fill { path, color: c, shadow, rrect } => {
                    if let Some(s) = shadow {
                        let r = rrect.unwrap_or_else(|| RoundedRect::from_rect(path.bounding_box(), 0.0));
                        let radius = r.radii().top_left;
                        scene.draw_blurred_rounded_rect(id, r.rect(), color(s.color), radius, s.sigma as f64);
                    }
                    scene.fill(Fill::NonZero, id, color(*c), None, path);
                }
                Item::Stroke { path, color: c, width } => {
                    scene.stroke(&Stroke::new(*width as f64).with_caps(Cap::Butt), id, color(*c), None, path);
                }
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
