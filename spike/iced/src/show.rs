//! Полный кадр LoopViz нативно: источник кадра (звук, MIDI, тема) -> слои (небо на wgpu, JS-моды через vello)
//! -> compositor. Общий код для экспорта и превью в окне iced.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use iced::wgpu;
use serde_json::json;

use crate::analysis::{self, Analysis};
use crate::compose::{Compositor, Layer, Post, ThemeColors};
use crate::midi::Note;
use crate::modhost::ModHost;
use crate::painter::Fonts;
use crate::sky::{self, SkyPipeline, Theme};
use crate::vpainter::{Target, VPainter};

const LOOKBEHIND: f32 = 0.5;
const LOOKAHEAD: f32 = 2.0;
const FEATHER: f32 = 0.06;
/// Спектр из 64 полос в спайке не считается: моды теста его не читают.
const SPECTRUM_ZERO: [f32; 64] = [0.0; 64];

/// Раскладка по умолчанию (layout.ts): hero 0.5, midi 0.3, wave 0.2, без зазоров.
pub fn slot_rects(w: u32, h: u32) -> [[f32; 4]; 3] {
    let ratios = [0.5f32, 0.3, 0.2];
    let mut acc = 0.0;
    let mut cursor: f32 = 0.0;
    let mut out = [[0.0; 4]; 3];
    for (i, r) in ratios.iter().enumerate() {
        acc += r;
        let top = cursor.round();
        let bottom = if i == 2 { h as f32 } else { (acc * h as f32).round() };
        cursor = acc * h as f32;
        out[i] = [0.0, top, w as f32, bottom - top];
    }
    out
}

/// Накопленные времена стадий, мс.
#[derive(Default, Clone, Copy)]
pub struct Timings {
    pub frames: u32,
    pub frame_json: f64,
    pub js: f64,
    pub vello_scene: f64,
    pub gpu_record: f64,
}

pub struct Content {
    pub analysis: Analysis,
    pub notes: Vec<Note>,
    pub pitch_range: (u8, u8),
    pub theme: Theme,
    pub fonts: Arc<Fonts>,
    host: ModHost,
    /// (ключ мода, параметры JSON)
    mods: Vec<(&'static str, String)>,
    pub post: Post,
}

impl Content {
    pub fn load(wav: &Path, mid: &Path, mods_dir: &Path, font: &Path) -> Result<Content, String> {
        let clip = crate::audio::decode(wav)?;
        let analysis = analysis::analyze(&clip.mono(), clip.sample_rate);
        let notes = crate::midi::load(mid)?;
        let lo = notes.iter().map(|n| n.pitch).min().unwrap_or(48);
        let hi = notes.iter().map(|n| n.pitch).max().unwrap_or(72);
        let fonts = Arc::new(Fonts::load(&[("JetBrains Mono", font)])?);
        let host = ModHost::new(fonts.clone())?;
        let mut mods = Vec::new();
        for (key, folder) in [("midi", "midi-roll"), ("wave", "example-bars"), ("overlay", "overlay-text")] {
            let (_, info) = host.load(key, &mods_dir.join(folder))?;
            mods.push((key, serde_json::to_string(&info.params).unwrap()));
        }
        let peaks: Vec<f32> = analysis.peaks.clone();
        host.set_static(&serde_json::to_string(&json!({ "peaks": peaks })).unwrap())?;
        Ok(Content { analysis, notes, pitch_range: (lo, hi), theme: sky::ember_theme(), fonts, host, mods, post: Post::default() })
    }

    pub fn duration(&self) -> f32 {
        self.analysis.duration
    }

    /// FrameInput в JSON (как frame-builder.ts), без пиков: они переданы один раз.
    pub fn frame_json(&self, t: f32, w: u32, h: u32) -> String {
        let a = &self.analysis;
        let dur = a.duration.max(1e-3);
        let lt = t.rem_euclid(dur);
        let s = a.sample(lt);
        let beat = lt * a.bpm / 60.0;
        let note = |n: &Note, shift: f32| json!({ "pitch": n.pitch, "velocity": n.velocity, "start": n.start + shift, "end": n.end + shift, "track": n.track });
        let mut window = Vec::new();
        let mut active = Vec::new();
        for shift in [-dur, 0.0, dur] {
            for n in &self.notes {
                let (s0, e0) = (n.start + shift, n.end + shift);
                if e0 >= lt - LOOKBEHIND && s0 <= lt + LOOKAHEAD {
                    window.push(note(n, shift));
                    if s0 <= lt && lt < e0 {
                        active.push(note(n, shift));
                    }
                }
            }
        }
        let th = &self.theme;
        json!({
            "t": t, "loopT": lt, "beat": beat, "bar": beat / 4.0, "bpm": a.bpm,
            "audio": { "rms": s.rms, "onset": s.onset, "bands": s.bands, "spectrum": SPECTRUM_ZERO.to_vec() },
            "midi": { "active": active, "window": window, "range": [self.pitch_range.0, self.pitch_range.1], "lookbehind": LOOKBEHIND, "lookahead": LOOKAHEAD },
            "wave": { "progress": lt / dur, "fragment": { "start": 0.0, "end": 1.0 } },
            "theme": { "bg": th.bg, "ink": th.ink, "accent": th.accent, "accentGlow": th.accent_glow, "grain": 0.5, "glow": th.glow },
            "size": { "w": w, "h": h, "dpr": 1 },
        })
        .to_string()
    }
}

/// GPU-часть кадра: текстуры слоёв, vello, небо и compositor на одном устройстве.
pub struct Gpu {
    pub w: u32,
    pub h: u32,
    rects: [[f32; 4]; 3],
    sky: SkyPipeline,
    hero: wgpu::TextureView,
    vp: VPainter,
    layers: [Target; 3],
    pub comp: Compositor,
}

impl Gpu {
    pub fn new(device: &wgpu::Device, content: &Content, w: u32, h: u32) -> Result<Gpu, String> {
        let rects = slot_rects(w, h);
        let hero = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("hero"),
                size: wgpu::Extent3d { width: w, height: rects[0][3] as u32, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let layers = [
            Target::new(device, w, rects[1][3] as u32),
            Target::new(device, w, rects[2][3] as u32),
            Target::new(device, w, h),
        ];
        Ok(Gpu {
            w,
            h,
            rects,
            sky: SkyPipeline::new_linear(device),
            hero,
            vp: VPainter::new(device, content.fonts.clone())?,
            layers,
            comp: Compositor::new(device, w, h),
        })
    }

    /// Рисует кадр t. Слои vello отправляются в очередь сразу, небо и compositor пишутся в `encoder`.
    /// `target`: None — во внутреннюю цель compositor (экспорт), иначе в чужую (экран).
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        content: &Content,
        t: f32,
        target: Option<(&wgpu::TextureView, wgpu::TextureFormat)>,
        timings: &mut Timings,
    ) -> Result<(), String> {
        let (w, h) = (self.w, self.h);
        let t0 = Instant::now();
        let frame = content.frame_json(t, w, h);
        content.host.set_frame(&frame)?;
        let t1 = Instant::now();
        let sizes = [(w, self.rects[1][3] as u32), (w, self.rects[2][3] as u32), (w, h)];
        let mut lists = Vec::with_capacity(3);
        for ((key, params), (lw, lh)) in content.mods.iter().zip(sizes) {
            lists.push(content.host.draw(key, params, lw, lh)?);
        }
        let t2 = Instant::now();
        let mut scene_ms = 0.0;
        for ((list, target), (lw, lh)) in lists.iter().zip(&self.layers).zip(sizes) {
            let s = Instant::now();
            self.vp.build(list)?;
            scene_ms += s.elapsed().as_secs_f64() * 1000.0;
            self.vp.render(device, queue, &target.view, lw, lh)?;
        }
        let t3 = Instant::now();
        // Отладка: SPIKE_DUMP_LAYERS=<папка> сохраняет слои vello первого кадра в PNG.
        if let Ok(dir) = std::env::var("SPIKE_DUMP_LAYERS") {
            if timings.frames == 0 {
                for (i, (target, (lw, lh))) in self.layers.iter().zip(sizes).enumerate() {
                    let px = target.read(device, queue);
                    if let Some(mut img) = tiny_skia::Pixmap::new(lw, lh) {
                        for (d, s) in img.pixels_mut().iter_mut().zip(px.chunks_exact(4)) {
                            let a = s[3] as f32 / 255.0;
                            let pm = |c: u8| (c as f32 * a).round() as u8;
                            *d = tiny_skia::PremultipliedColorU8::from_rgba(pm(s[0]), pm(s[1]), pm(s[2]), s[3]).unwrap();
                        }
                        let _ = img.save_png(format!("{dir}/layer-{i}.png"));
                    }
                }
            }
        }
        let hero_rect = self.rects[0];
        let theme = &content.theme;
        let (u, _) = sky::halo_frame(
            Some(&content.analysis),
            t.rem_euclid(content.duration().max(1e-3)),
            &sky::HaloParams { react: 0.8, glow: 0.6, halo: 0.7, aspect: hero_rect[2] / hero_rect[3] },
            theme,
        );
        self.sky.render_offscreen(queue, encoder, &self.hero, &u);
        let tc = ThemeColors { bg: theme.bg, ink: theme.ink, accent_glow: theme.accent_glow, glow: theme.glow };
        let layers = [
            Layer { view: &self.hero, rect: hero_rect, glow: 0.9, srgb: false, feather: [0.0, FEATHER] },
            Layer { view: &self.layers[0].view, rect: self.rects[1], glow: 0.6, srgb: true, feather: [FEATHER, FEATHER] },
            Layer { view: &self.layers[1].view, rect: self.rects[2], glow: 0.5, srgb: true, feather: [FEATHER, 0.0] },
        ];
        self.comp.scene(device, queue, encoder, &layers, &tc, &content.post);
        self.comp.finish(device, queue, encoder, &tc, &content.post, t, Some(&self.layers[2].view), target);
        let t4 = Instant::now();
        timings.frames += 1;
        timings.frame_json += (t1 - t0).as_secs_f64() * 1000.0;
        timings.js += (t2 - t1).as_secs_f64() * 1000.0;
        timings.vello_scene += scene_ms;
        timings.gpu_record += (t4 - t2).as_secs_f64() * 1000.0 - scene_ms;
        let _ = t3;
        Ok(())
    }
}
