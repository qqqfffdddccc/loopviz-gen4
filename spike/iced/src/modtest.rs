//! `--modtest <refs> <mods2>`: строгое сравнение модов v2 (QuickJS + tiny-skia / naga + wgpu) с эталонами из Tauri.
//! Эталоны пишет apps/desktop/src/mods/refdump.ts (LOOPVIZ_REFDUMP): те же кадры, те же параметры.
//! Сравнение по видимому результату: sRGB 8 бит с премультипликацией альфой, метрики на кадр и картинки ref | native | diff.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use iced::wgpu;
use serde::Deserialize;
use tiny_skia::{Pixmap, PremultipliedColorU8};

use crate::modhost::ModHost;
use crate::painter::{self, Fonts};
use crate::shadermod::ShaderMod;
use crate::vpainter::{Target, VPainter};

#[derive(Deserialize)]
struct Refs {
    #[serde(rename = "userAgent")]
    user_agent: String,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    #[serde(rename = "moduleId")]
    module_id: String,
    w: u32,
    h: u32,
    params: serde_json::Value,
    frames: Vec<serde_json::Value>,
    files: Vec<String>,
    #[serde(rename = "renderMs")]
    render_ms: Vec<f64>,
    #[serde(rename = "flipY")]
    flip_y: bool,
}

const REPEAT: usize = 10;

fn mod_folder(module_id: &str) -> &str {
    match module_id {
        "mod.example-glow-orb" => "example-glow-orb",
        "mod.example-bars" => "example-bars",
        "builtin.overlay.text" => "overlay-text",
        "builtin.midi.roll" => "midi-roll",
        other => other,
    }
}

fn srgb8(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0).round() as u8
}

/// float RGBA (линейный) -> RGBA8 sRGB без премультипликации.
fn f32_to_rgba8(px: &[f32], w: u32, h: u32, flip: bool) -> Vec<u8> {
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h as usize {
        let sy = if flip { h as usize - 1 - y } else { y };
        for x in 0..w as usize {
            let s = (sy * w as usize + x) * 4;
            let d = (y * w as usize + x) * 4;
            out[d] = srgb8(px[s]);
            out[d + 1] = srgb8(px[s + 1]);
            out[d + 2] = srgb8(px[s + 2]);
            out[d + 3] = (px[s + 3].clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    out
}

fn premul(p: &[u8]) -> [f32; 4] {
    let a = p[3] as f32 / 255.0;
    [p[0] as f32 * a, p[1] as f32 * a, p[2] as f32 * a, p[3] as f32]
}

#[derive(Default, Clone, Copy)]
struct Metrics {
    max: f32,
    mean: f32,
    over2: f64,
    over8: f64,
    psnr: f64,
}

fn compare(a: &[u8], b: &[u8]) -> (Metrics, Vec<f32>) {
    let n = a.len() / 4;
    let mut diff = vec![0.0f32; n];
    let (mut sum, mut sq, mut over2, mut over8, mut max) = (0.0f64, 0.0f64, 0usize, 0usize, 0.0f32);
    for i in 0..n {
        let (pa, pb) = (premul(&a[i * 4..i * 4 + 4]), premul(&b[i * 4..i * 4 + 4]));
        let d = (0..4).map(|c| (pa[c] - pb[c]).abs()).fold(0.0f32, f32::max);
        for c in 0..4 {
            let e = (pa[c] - pb[c]) as f64;
            sum += e.abs();
            sq += e * e;
        }
        diff[i] = d;
        max = max.max(d);
        over2 += (d > 2.0) as usize;
        over8 += (d > 8.0) as usize;
    }
    let mse = sq / (n * 4) as f64;
    let psnr = if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0 * 255.0 / mse).log10() };
    (
        Metrics { max, mean: (sum / (n * 4) as f64) as f32, over2: over2 as f64 * 100.0 / n as f64, over8: over8 as f64 * 100.0 / n as f64, psnr },
        diff,
    )
}

/// Картинка для глаз: ref | native | diff (x8), прозрачное поверх клетки.
fn save_triplet(path: &Path, a: &[u8], b: &[u8], diff: &[f32], w: u32, h: u32) {
    let Some(mut img) = Pixmap::new(w * 3, h) else { return };
    let checker = |x: u32, y: u32| if ((x / 8) + (y / 8)) % 2 == 0 { 255.0 } else { 225.0 };
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            for (k, src) in [a, b].iter().enumerate() {
                let al = src[i + 3] as f32 / 255.0;
                let bg = checker(x, y);
                let c = |v: u8| (v as f32 * al + bg * (1.0 - al)).round() as u8;
                img.pixels_mut()[(y * w * 3 + x + k as u32 * w) as usize] =
                    PremultipliedColorU8::from_rgba(c(src[i]), c(src[i + 1]), c(src[i + 2]), 255).unwrap();
            }
            let d = (diff[(y * w + x) as usize] * 8.0).min(255.0) as u8;
            img.pixels_mut()[(y * w * 3 + x + 2 * w) as usize] = PremultipliedColorU8::from_rgba(d, d / 4, 0, 255).unwrap();
        }
    }
    let _ = img.save_png(path);
}

fn device() -> (wgpu::Device, wgpu::Queue, String) {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::from_env().unwrap_or(wgpu::Backends::all()),
        ..Default::default()
    });
    let adapter = iced::futures::executor::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::from_env().unwrap_or(wgpu::PowerPreference::HighPerformance),
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .expect("нет адаптера");
    let info = adapter.get_info();
    let (d, q) = iced::futures::executor::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("нет устройства");
    (d, q, format!("{} ({:?})", info.name, info.backend))
}

fn find_font(repo: &Path) -> PathBuf {
    let base = repo.join("node_modules/.bun");
    std::fs::read_dir(&base)
        .ok()
        .and_then(|it| it.filter_map(Result::ok).find(|e| e.file_name().to_string_lossy().starts_with("@fontsource+jetbrains-mono@")))
        .map(|e| e.path().join("node_modules/@fontsource/jetbrains-mono/files/jetbrains-mono-latin-400-normal.woff"))
        .expect("нет @fontsource/jetbrains-mono в node_modules (bun install)")
}

pub fn run(refs_dir: &Path, mods_dir: &Path) -> Result<(), String> {
    let refs: Refs = serde_json::from_str(&std::fs::read_to_string(refs_dir.join("cases.json")).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let repo = mods_dir.join("../../..").canonicalize().map_err(|e| e.to_string())?;
    let font = find_font(&repo);
    let fonts = Arc::new(Fonts::load(&[("JetBrains Mono", font.as_path())])?);
    let host = ModHost::new(fonts.clone())?;
    let (device, queue, adapter) = device();
    let use_vello = std::env::var("SPIKE_RASTER").as_deref() == Ok("vello");
    let mut vp = if use_vello { Some(VPainter::new(&device, fonts.clone())?) } else { None };
    let (mut t_build_total, mut t_gpu_total) = (0.0f64, 0.0f64);
    let out_dir = refs_dir.join("out");
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    println!("[modtest] эталон: {}", refs.user_agent);
    println!(
        "[modtest] нативно: QuickJS (rquickjs) + {}; размытие {}; wgpu {adapter}",
        match std::env::var("SPIKE_RASTER").as_deref() { Ok("tiny-skia") => "tiny-skia", Ok("vello") => "vello (GPU)", _ => "zeno (точное покрытие)" },
        if std::env::var("SPIKE_BLUR").as_deref() == Ok("gauss") { "Гаусс" } else { "3 x box" }
    );
    println!(
        "{:<16} {:>2} {:>5} {:>6} {:>7} {:>7} {:>7} | {:>8} {:>8} {:>8} {:>8} {:>8}",
        "случай", "к", "max", "mean", ">2,%", ">8,%", "PSNR", "WebKit", "кадр→JS", "JS", "растр", "всего"
    );
    let mut report = Vec::new();
    for case in &refs.cases {
        let folder = mods_dir.join(mod_folder(&case.module_id));
        let key = case.name.as_str();
        let (manifest, info) = host.load(key, &folder).map_err(|e| format!("{}: {e}", case.name))?;
        let shader = match info.kind.as_str() {
            "shader" => {
                let s = ShaderMod::new(&device, info.fragment.as_deref().unwrap_or(""), &info.uniforms).map_err(|e| format!("{}: {e}", case.name))?;
                println!("[modtest] {}: GLSL мода -> WGSL {} строк", manifest.id, s.wgsl_lines);
                Some(s)
            }
            _ => None,
        };
        // Параметры берём из эталона: так сравнивается рендер, а не значения по умолчанию.
        let params = serde_json::to_string(&case.params).unwrap();
        if info.params.as_object().map(|o| o.len()) != case.params.as_object().map(|o| o.len()) {
            println!("[modtest] {}: внимание, набор параметров отличается от эталона", case.name);
        }
        for (i, frame) in case.frames.iter().enumerate() {
            let frame_json = serde_json::to_string(frame).unwrap();
            let (mut t_set, mut t_js, mut t_raster) = (0.0, 0.0, 0.0);
            let mut native = Vec::new();
            for _ in 0..REPEAT {
                let t0 = Instant::now();
                host.set_frame(&frame_json)?;
                let t1 = Instant::now();
                match &shader {
                    Some(s) => {
                        let values = host.update(key, &params, case.w, case.h)?;
                        let t2 = Instant::now();
                        let values: serde_json::Value = serde_json::from_str(&values).map_err(|e| e.to_string())?;
                        let bytes = s.pack(frame, &values, case.w as f32 / case.h.max(1) as f32);
                        let px = s.render(&device, &queue, &bytes, case.w, case.h);
                        native = f32_to_rgba8(&px, case.w, case.h, false);
                        t_js += (t2 - t1).as_secs_f64();
                        t_raster += t2.elapsed().as_secs_f64();
                    }
                    None => {
                        let list = host.draw(key, &params, case.w, case.h)?;
                        let t2 = Instant::now();
                        native = if let Some(vp) = vp.as_mut() {
                            // Сборка сцены на CPU, потом рендер на GPU (ждём завершения), чтение только для сравнения.
                            let target = Target::new(&device, case.w, case.h);
                            let tb = Instant::now();
                            vp.build(&list)?;
                            let tg = Instant::now();
                            vp.render(&device, &queue, &target.view, case.w, case.h)?;
                            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                            t_build_total += (tg - tb).as_secs_f64();
                            t_gpu_total += tg.elapsed().as_secs_f64();
                            target.read(&device, &queue)
                        } else if std::env::var("SPIKE_RASTER").as_deref() == Ok("tiny-skia") {
                            painter::straight_rgba(&painter::render(&list, case.w, case.h, &fonts)?)
                        } else {
                            painter::render_analytic(&list, case.w, case.h, &fonts)?
                        };
                        t_js += (t2 - t1).as_secs_f64();
                        t_raster += t2.elapsed().as_secs_f64();
                    }
                }
                t_set += (t1 - t0).as_secs_f64();
            }
            let ms = |s: f64| s * 1000.0 / REPEAT as f64;
            let raw = std::fs::read(refs_dir.join(&case.files[i])).map_err(|e| e.to_string())?;
            let reference = if case.files[i].ends_with(".f32") {
                let floats: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
                f32_to_rgba8(&floats, case.w, case.h, case.flip_y)
            } else {
                raw
            };
            if std::env::var_os("SPIKE_DUMP_NATIVE").is_some() {
                let _ = std::fs::write(out_dir.join(format!("{}-{i}.native.rgba8", case.name)), &native);
                let _ = std::fs::write(out_dir.join(format!("{}-{i}.ref.rgba8", case.name)), &reference);
            }
            let (m, diff) = compare(&reference, &native);
            save_triplet(&out_dir.join(format!("{}-{i}.png", case.name)), &reference, &native, &diff, case.w, case.h);
            let total = ms(t_set) + ms(t_js) + ms(t_raster);
            if use_vello && shader.is_none() {
                println!("    vello: сцена {:.2} мс, GPU {:.2} мс", ms(t_build_total), ms(t_gpu_total));
                t_build_total = 0.0;
                t_gpu_total = 0.0;
            }
            println!(
                "{:<16} {:>2} {:>5.0} {:>6.3} {:>7.3} {:>7.3} {:>7.1} | {:>8.2} {:>8.2} {:>8.2} {:>8.2} {:>8.2}",
                case.name, i, m.max, m.mean, m.over2, m.over8, m.psnr, case.render_ms[i], ms(t_set), ms(t_js), ms(t_raster), total
            );
            report.push(serde_json::json!({
                "case": case.name, "frame": i, "max": m.max, "mean": m.mean, "over2": m.over2, "over8": m.over8,
                "psnr": if m.psnr.is_finite() { m.psnr } else { 999.0 },
                "webkitMs": case.render_ms[i], "frameToJsMs": ms(t_set), "jsMs": ms(t_js), "rasterMs": ms(t_raster),
            }));
        }
    }
    if let Some(vp) = &vp {
        if vp.skipped_shadows > 0 {
            println!("[modtest] vello: пропущено теней не у скруглённых прямоугольников: {}", vp.skipped_shadows);
        }
    }
    std::fs::write(refs_dir.join("report.json"), serde_json::to_string_pretty(&report).unwrap()).map_err(|e| e.to_string())?;
    println!("[modtest] картинки: {}", out_dir.display());
    Ok(())
}
