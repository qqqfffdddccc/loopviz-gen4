//! `--export <wav> <mid> <out.mp4> [fps]`: нативный экспорт ролика 1080x1920.
//! Кадр собирается на GPU (show.rs), упаковывается в yuv420p там же, читается через кольцо из двух буферов
//! (пока GPU рисует кадр i, CPU готовит i+1 и отдаёт i-1) и уходит в ffmpeg из отдельного потока.
//! Аргументы ffmpeg те же, что в apps/desktop/src-tauri/src/ffmpeg.rs.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Instant;

use iced::wgpu;

use crate::show::{Content, Gpu, Timings};

const W: u32 = 1080;
const H: u32 = 1920;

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

fn encoder_args() -> Vec<String> {
    match std::env::var("SPIKE_ENCODER").as_deref() {
        Ok("nvenc") => ["-c:v", "h264_nvenc", "-b:v", "20M"].map(String::from).to_vec(),
        Ok("x264fast") => ["-c:v", "libx264", "-crf", "16", "-preset", "veryfast"].map(String::from).to_vec(),
        _ => ["-c:v", "libx264", "-crf", "16", "-preset", "medium"].map(String::from).to_vec(),
    }
}

pub fn find_font(repo: &Path) -> std::path::PathBuf {
    let base = repo.join("node_modules/.bun");
    std::fs::read_dir(&base)
        .ok()
        .and_then(|it| it.filter_map(Result::ok).find(|e| e.file_name().to_string_lossy().starts_with("@fontsource+jetbrains-mono@")))
        .map(|e| e.path().join("node_modules/@fontsource/jetbrains-mono/files/jetbrains-mono-latin-400-normal.woff"))
        .expect("нет @fontsource/jetbrains-mono в node_modules (bun install)")
}

pub fn run(wav: &Path, mid: &Path, out: &Path, fps: u32) -> Result<(), String> {
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let font = find_font(&here.join("../.."));
    let t_load = Instant::now();
    let content = Content::load(wav, mid, &here.join("mods2"), &font)?;
    let (device, queue, adapter) = device();
    let mut gpu = Gpu::new(&device, &content, W, H)?;
    let load_ms = t_load.elapsed().as_secs_f64() * 1000.0;
    let frames = std::env::var("SPIKE_EXPORT_FRAMES").ok().and_then(|v| v.parse().ok()).unwrap_or((content.duration() * fps as f32).round() as u32);
    println!("[export] {adapter}; {W}x{H} @ {fps}, кадров {frames} ({:.2} с), загрузка {load_ms:.0} мс", content.duration());

    let mut args: Vec<String> = ["-hide_banner", "-loglevel", "warning", "-nostats", "-y", "-f", "rawvideo", "-pix_fmt", "yuv420p", "-color_range", "tv", "-colorspace", "bt709"]
        .map(String::from)
        .to_vec();
    args.extend(["-s".into(), format!("{W}x{H}"), "-r".into(), fps.to_string(), "-i".into(), "pipe:0".into(), "-i".into(), wav.display().to_string()]);
    args.extend(["-map", "0:v:0", "-map", "1:a:0", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"].map(String::from));
    args.extend(encoder_args());
    args.extend(["-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "320k", "-shortest", "-movflags", "+faststart", "-f", "mp4"].map(String::from));
    args.push(out.display().to_string());
    println!("[export] ffmpeg {}", encoder_args().join(" "));
    let mut child = Command::new("ffmpeg").args(&args).stdin(Stdio::piped()).spawn().map_err(|e| format!("ffmpeg: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("нет stdin у ffmpeg")?;

    // Поток записи: ffmpeg читает в своём темпе, рендер не ждёт кодирования, пока очередь не заполнена.
    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(4);
    let writer = std::thread::spawn(move || -> Result<f64, String> {
        let mut busy = 0.0;
        for frame in rx {
            let s = Instant::now();
            stdin.write_all(&frame).map_err(|e| format!("ffmpeg перестал принимать кадры: {e}"))?;
            busy += s.elapsed().as_secs_f64();
        }
        Ok(busy)
    });

    let row = W.div_ceil(256) * 256;
    let yuv_h = H * 3 / 2;
    let staging: Vec<wgpu::Buffer> = (0..2)
        .map(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("yuv staging"),
                size: (row * yuv_h) as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            })
        })
        .collect();
    let mut pending: Option<(usize, wgpu::SubmissionIndex)> = None;
    let mut timings = Timings::default();
    let (mut wait_ms, mut copy_ms, mut send_ms) = (0.0f64, 0.0f64, 0.0f64);
    let take = |slot: usize, idx: wgpu::SubmissionIndex, wait_ms: &mut f64, copy_ms: &mut f64| -> Vec<u8> {
        let s = Instant::now();
        let slice = staging[slot].slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::Wait { submission_index: Some(idx), timeout: None }).unwrap();
        *wait_ms += s.elapsed().as_secs_f64() * 1000.0;
        let c = Instant::now();
        let data = slice.get_mapped_range();
        let mut frame = Vec::with_capacity((W * yuv_h) as usize);
        for y in 0..yuv_h as usize {
            frame.extend_from_slice(&data[y * row as usize..y * row as usize + W as usize]);
        }
        drop(data);
        staging[slot].unmap();
        *copy_ms += c.elapsed().as_secs_f64() * 1000.0;
        frame
    };

    let start = Instant::now();
    for i in 0..frames {
        let t = i as f32 / fps as f32;
        let slot = (i % 2) as usize;
        let mut encoder = device.create_command_encoder(&Default::default());
        gpu.render(&device, &queue, &mut encoder, &content, t, None, &mut timings)?;
        gpu.comp.pack_yuv(&device, &mut encoder);
        encoder.copy_texture_to_buffer(
            gpu.comp.yuv.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &staging[slot],
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
            },
            wgpu::Extent3d { width: W, height: yuv_h, depth_or_array_layers: 1 },
        );
        let idx = queue.submit([encoder.finish()]);
        if i == 0 {
            if let Ok(dir) = std::env::var("SPIKE_DUMP_LAYERS") {
                let px = crate::vpainter::read_rgba8(&device, &queue, &gpu.comp.out, W, H);
                if let Some(mut img) = tiny_skia::Pixmap::new(W, H) {
                    for (d, s) in img.pixels_mut().iter_mut().zip(px.chunks_exact(4)) {
                        *d = tiny_skia::PremultipliedColorU8::from_rgba(s[0], s[1], s[2], 255).unwrap();
                    }
                    let _ = img.save_png(format!("{dir}/frame-0.png"));
                }
            }
        }
        if let Some((prev, prev_idx)) = pending.take() {
            let frame = take(prev, prev_idx, &mut wait_ms, &mut copy_ms);
            let s = Instant::now();
            tx.send(frame).map_err(|_| "поток записи завершился")?;
            send_ms += s.elapsed().as_secs_f64() * 1000.0;
        }
        pending = Some((slot, idx));
        if i % 120 == 0 {
            println!("[export] кадр {i}/{frames}, {:.1} к/с", (i + 1) as f64 / start.elapsed().as_secs_f64());
        }
    }
    if let Some((prev, prev_idx)) = pending.take() {
        let frame = take(prev, prev_idx, &mut wait_ms, &mut copy_ms);
        tx.send(frame).map_err(|_| "поток записи завершился")?;
    }
    drop(tx);
    let render_s = start.elapsed().as_secs_f64();
    let write_s = writer.join().map_err(|_| "поток записи упал")??;
    let status = child.wait().map_err(|e| e.to_string())?;
    let total_s = start.elapsed().as_secs_f64();
    if !status.success() {
        return Err(format!("ffmpeg завершился с ошибкой: {status}"));
    }
    let n = timings.frames.max(1) as f64;
    println!(
        "[export] готово: {out}; кадров {frames} за {total_s:.2} с ({:.1} к/с, {:.2}x реального времени); рендер без ожидания кодирования {render_s:.2} с",
        frames as f64 / total_s,
        content.duration() as f64 / total_s,
        out = out.display()
    );
    println!(
        "[export] на кадр, мс: кадр->JS {:.2}, JS модов {:.2}, сцены vello {:.2}, запись GPU-команд {:.2}, ожидание GPU {:.2}, копирование {:.2}, очередь в ffmpeg {:.2}; ffmpeg занят записью {:.2}",
        timings.frame_json / n,
        timings.js / n,
        timings.vello_scene / n,
        timings.gpu_record / n,
        wait_ms / n,
        copy_ms / n,
        send_ms / n,
        write_s * 1000.0 / n
    );
    Ok(())
}
