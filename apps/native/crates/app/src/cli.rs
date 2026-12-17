//! Режимы без окна: `--sheet <папка> [аудио] [midi]` — каждый встроенный модуль в своём слоте, PNG и общий лист;
//! `--export <out.mp4> <аудио> [midi] [fps]` — экспорт ролика из командной строки.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{mpsc, Arc};

use loopviz_core::analysis;
use loopviz_core::audio;
use loopviz_core::layout::Slot;
use loopviz_core::midi::{self, MidiQuery};
use loopviz_core::timeline::{Fragment, Timeline};
use loopviz_mods::builtin::BUILTINS;
use loopviz_mods::fonts::Fonts;
use loopviz_mods::host::Manifest;
use loopviz_render::export::{self, Codec, ExportConfig, ExportEvent};
use loopviz_render::renderer::FrameRenderer;
use loopviz_render::scene::{SceneBuilder, SceneSpec, SlotModule};

pub(crate) fn write_png(path: &Path, rgba: &[u8], w: u32, h: u32) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().and_then(|mut wr| wr.write_image_data(rgba)).map_err(|e| e.to_string())
}

/// Спецификация сцены по файлам: аудио, MIDI и модули по умолчанию.
pub fn spec_from_files(audio_path: Option<&Path>, midi_path: Option<&Path>, scene: &mut SceneBuilder) -> Result<(SceneSpec, Option<Arc<audio::Clip>>), String> {
    let mut spec = SceneSpec::default();
    let mut clip = None;
    let model = midi_path.map(midi::load).transpose()?;
    if let Some(p) = audio_path {
        let c = audio::decode(p)?;
        let a = analysis::analyze(&c.mono(), c.sample_rate);
        let bpm = model.as_ref().and_then(|m| m.tempo).unwrap_or(a.bpm);
        spec.timeline = Timeline { bpm, fragment: Fragment { start_sec: 0.0, end_sec: a.duration }, ..Timeline::default() };
        spec.analysis = Some(Arc::new(a));
        clip = Some(Arc::new(c));
    }
    if let Some(m) = &model {
        spec.midi = Some(Arc::new(MidiQuery::new(m, 0.0)));
    }
    for b in BUILTINS {
        let manifest: Manifest = serde_json::from_str(b.manifest).map_err(|e| e.to_string())?;
        let info = scene.inspect(b.source)?;
        let default = matches!(manifest.id.as_str(), "builtin.hero.sky-collage" | "builtin.midi.roll" | "builtin.wave.mirror" | "builtin.overlay.text");
        if default {
            spec.modules.insert(info.slot, SlotModule { id: manifest.id, source: Arc::from(b.source), params: Default::default() });
        }
    }
    Ok((spec, clip))
}

pub fn sheet(args: &[String]) -> Result<(), String> {
    let out = PathBuf::from(args.first().ok_or("--sheet <папка> [аудио] [midi]")?);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let fonts = Arc::new(Fonts::builtin());
    let mut scene = SceneBuilder::new(fonts.clone())?;
    let (base, _) = spec_from_files(args.get(1).map(Path::new), args.get(2).map(Path::new), &mut scene)?;
    let (device, queue, adapter) = export::headless_device()?;
    println!("[sheet] {adapter}");
    let mut renderer = FrameRenderer::new(&device, &fonts)?;
    let (w, h) = (360u32, 640u32);
    let mut tiles: Vec<(String, Vec<u8>)> = Vec::new();
    // Встроенные модули и примеры модов из examples/mods.
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/mods");
    let mut sources: Vec<(String, String, String)> = BUILTINS.iter().map(|b| (b.id.to_string(), b.manifest.to_string(), b.source.to_string())).collect();
    if let Ok(read) = std::fs::read_dir(&examples) {
        let mut dirs: Vec<PathBuf> = read.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.join("manifest.json").is_file()).collect();
        dirs.sort();
        for d in dirs {
            let m = std::fs::read_to_string(d.join("manifest.json")).map_err(|e| e.to_string())?;
            let src = std::fs::read_to_string(d.join("index.js")).map_err(|e| e.to_string())?;
            sources.push((d.file_name().unwrap().to_string_lossy().into_owned(), m, src));
        }
    }
    for (dir_id, manifest_text, source) in &sources {
        let manifest: Manifest = serde_json::from_str(manifest_text).map_err(|e| e.to_string())?;
        let info = scene.inspect(source)?;
        let mut spec = base.clone();
        spec.modules.insert(info.slot, SlotModule { id: manifest.id.clone(), source: Arc::from(source.as_str()), params: Default::default() });
        // Несколько кадров, чтобы модули с состоянием (кеши онсетов) вошли в режим.
        let mut rgba = Vec::new();
        for t in [0.5f32, 1.0, 2.2] {
            let frame = scene.build(&spec, t, w, h);
            rgba = export::render_rgba(&device, &queue, &mut renderer, &frame);
        }
        let errs: Vec<String> = scene.errors.iter().map(|(s, e)| format!("{}: {e}", s.id())).chain(renderer.errors.iter().map(|(s, e)| format!("{}: {e}", s.id()))).collect();
        println!("[sheet] {:<26} {:<7} {}", manifest.id, info.slot.id(), if errs.is_empty() { "ok".to_string() } else { format!("ОШИБКА {}", errs.join("; ")) });
        write_png(&out.join(format!("{dir_id}.png")), &rgba, w, h)?;
        tiles.push((dir_id.clone(), rgba));
        let _ = Slot::ALL;
    }
    let cols = 8u32;
    let rows = (tiles.len() as u32).div_ceil(cols);
    let mut sheet = vec![255u8; (cols * w * rows * h * 4) as usize];
    for (i, (_, rgba)) in tiles.iter().enumerate() {
        let (cx, cy) = (i as u32 % cols, i as u32 / cols);
        for y in 0..h {
            let src = &rgba[(y * w * 4) as usize..((y + 1) * w * 4) as usize];
            let dst = (((cy * h + y) * cols * w + cx * w) * 4) as usize;
            sheet[dst..dst + src.len()].copy_from_slice(src);
        }
    }
    write_png(&out.join("sheet.png"), &sheet, cols * w, rows * h)?;
    println!("[sheet] {}", out.join("sheet.png").display());
    Ok(())
}

pub fn export_cli(args: &[String]) -> Result<(), String> {
    let out = PathBuf::from(args.first().ok_or("--export <out.mp4> <аудио> [midi] [fps]")?);
    let fonts = Arc::new(Fonts::builtin());
    let mut scene = SceneBuilder::new(fonts)?;
    let (spec, clip) = spec_from_files(args.get(1).map(Path::new), args.get(2).map(Path::new), &mut scene)?;
    let fps = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(60);
    let (tx, rx) = mpsc::channel();
    let handle = export::spawn(ExportConfig { spec, clip, width: 1080, height: 1920, fps, codec: Codec::H264, output: out }, tx, Arc::new(AtomicBool::new(false)));
    for ev in rx {
        match ev {
            ExportEvent::Started { encoder, frames } => println!("[export] {encoder}, кадров {frames}"),
            ExportEvent::Progress { frame, frames, fps } => {
                if frame % 120 < 15 || frame == frames {
                    println!("[export] {frame}/{frames}, {fps:.1} к/с")
                }
            }
            ExportEvent::Done { path, seconds, encoder } => println!("[export] готово {} за {seconds:.2} с ({encoder})", path.display()),
            ExportEvent::Failed(e) => return Err(e),
            ExportEvent::Cancelled => println!("[export] отменён"),
        }
    }
    let _ = handle.join();
    Ok(())
}

/// `--bench-scene [аудио] [midi]`: сколько стоит сборка кадра (JS модов и разбор списка команд) с каждым модулем.
pub fn bench_scene(args: &[String]) -> Result<(), String> {
    let fonts = Arc::new(Fonts::builtin());
    let mut scene = SceneBuilder::new(fonts)?;
    let (base, _) = spec_from_files(args.first().map(Path::new), args.get(1).map(Path::new), &mut scene)?;
    let frames = 300;
    for b in BUILTINS {
        let manifest: Manifest = serde_json::from_str(b.manifest).map_err(|e| e.to_string())?;
        let info = scene.inspect(b.source)?;
        // Только этот модуль: остальные слоты пустые, чтобы мерить его один.
        let mut spec = base.clone();
        spec.modules.clear();
        spec.modules.insert(info.slot, SlotModule { id: manifest.id.clone(), source: Arc::from(b.source), params: Default::default() });
        let _ = scene.build(&spec, 0.0, 1080, 1920);
        let start = std::time::Instant::now();
        for i in 0..frames {
            let _ = scene.build(&spec, i as f32 / 60.0, 1080, 1920);
        }
        println!("[bench] {:<26} {:.2} мс/кадр", manifest.id, start.elapsed().as_secs_f64() * 1000.0 / frames as f64);
    }
    Ok(())
}
