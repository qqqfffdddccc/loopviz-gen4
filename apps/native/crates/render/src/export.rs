//! Экспорт ролика: отдельный поток со своим хостом модов и своим GPU-устройством.
//! Кадр собирается так же, как в превью (SceneBuilder + FrameRenderer), упаковывается в yuv420p на GPU,
//! читается через кольцо из двух буферов и уходит в ffmpeg из отдельного потока записи.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Instant;

use loopviz_core::audio::{self, Clip};
use loopviz_mods::fonts::Fonts;

use crate::renderer::FrameRenderer;
use crate::scene::{SceneBuilder, SceneSpec};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    H264,
    Hevc,
}

#[derive(Clone)]
pub struct ExportConfig {
    pub spec: SceneSpec,
    pub clip: Option<Arc<Clip>>,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub codec: Codec,
    pub output: PathBuf,
}

#[derive(Clone, Debug)]
pub enum ExportEvent {
    Started { encoder: String, frames: u32 },
    Progress { frame: u32, frames: u32, fps: f32 },
    Done { path: PathBuf, seconds: f32, encoder: String },
    Failed(String),
    Cancelled,
}

/// Порядок поиска ffmpeg: LOOPVIZ_FFMPEG, рядом с программой, Homebrew, /usr/local, PATH.
pub fn resolve_ffmpeg() -> Result<PathBuf, String> {
    if let Some(custom) = std::env::var_os("LOOPVIZ_FFMPEG") {
        let path = PathBuf::from(custom);
        return if path.is_file() { Ok(path) } else { Err(format!("LOOPVIZ_FFMPEG указывает на несуществующий файл: {}", path.display())) };
    }
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
        candidates.push(dir.join(exe));
    }
    candidates.extend(["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg"].map(PathBuf::from));
    if let Some(paths) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&paths).map(|d| d.join(exe)));
    }
    candidates.into_iter().find(|p| p.is_file()).ok_or_else(|| "ffmpeg не найден: установите ffmpeg или задайте LOOPVIZ_FFMPEG".to_string())
}

fn is_4k(w: u32, h: u32) -> bool {
    w as u64 * h as u64 >= 3_000_000
}

/// Аппаратные кодировщики по системам, в порядке предпочтения. VA-API пробуется на каждом узле /dev/dri/renderD*.
fn hardware_candidates(codec: Codec) -> Vec<String> {
    let names: &[&str] = match (codec, std::env::consts::OS) {
        (Codec::H264, "macos") => &["h264_videotoolbox"],
        (Codec::Hevc, "macos") => &["hevc_videotoolbox"],
        (Codec::H264, "windows") => &["h264_nvenc", "h264_amf", "h264_qsv", "h264_mf"],
        (Codec::Hevc, "windows") => &["hevc_nvenc", "hevc_amf", "hevc_qsv", "hevc_mf"],
        (Codec::H264, _) => &["h264_nvenc", "h264_vaapi", "h264_qsv"],
        (Codec::Hevc, _) => &["hevc_nvenc", "hevc_vaapi", "hevc_qsv"],
    };
    let mut out = Vec::new();
    for name in names {
        if name.ends_with("_vaapi") {
            out.extend(render_nodes().into_iter().map(|node| format!("{name}@{}", node.display())));
        } else {
            out.push(name.to_string());
        }
    }
    out
}

/// Узлы рендера DRM (Linux), по возрастанию номера.
fn render_nodes() -> Vec<PathBuf> {
    let mut nodes: Vec<PathBuf> = std::fs::read_dir("/dev/dri")
        .map(|d| d.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("renderD"))).collect())
        .unwrap_or_default();
    nodes.sort();
    nodes
}

/// Аргументы ffmpeg для кодировщика: до входов (устройство) и после (фильтр, кодек, формат).
/// Имя VA-API кодировщика несёт устройство после `@`: `h264_vaapi@/dev/dri/renderD128`.
struct EncoderArgs {
    global: Vec<String>,
    output: Vec<String>,
}

fn encoder_args(encoder: &str, codec: Codec, w: u32, h: u32) -> EncoderArgs {
    let (name, device) = encoder.split_once('@').map_or((encoder, None), |(n, d)| (n, Some(d)));
    let big = is_4k(w, h);
    let software = name.starts_with("libx");
    let vaapi = name.ends_with("_vaapi");
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<String>>();
    let mut global = Vec::new();
    let mut output = Vec::new();
    if vaapi {
        global = s(&["-vaapi_device", device.unwrap_or("/dev/dri/renderD128")]);
        // Кадры уходят на GPU в NV12; формат на выходе задаёт сам VA-API.
        output.extend(s(&["-vf", "format=nv12,hwupload"]));
    }
    output.extend(s(&["-c:v", name]));
    let rate = match codec {
        Codec::H264 => if big { "60M" } else { "20M" },
        Codec::Hevc => if big { "45M" } else { "16M" },
    };
    if codec == Codec::Hevc {
        output.extend(s(&["-tag:v", "hvc1"]));
    }
    if software {
        output.extend(s(&["-crf", if codec == Codec::H264 { "16" } else { "18" }, "-preset", "medium"]));
    } else if vaapi {
        output.extend(s(&["-rc_mode", "VBR", "-b:v", rate]));
    } else {
        output.extend(s(&["-b:v", rate]));
    }
    if !vaapi {
        output.extend(s(&["-pix_fmt", "yuv420p"]));
    }
    EncoderArgs { global, output }
}

/// Пробное кодирование пары кадров: аппаратный кодировщик может числиться в сборке, но не стартовать.
fn encoder_works(ffmpeg: &Path, encoder: &str, codec: Codec, w: u32, h: u32) -> bool {
    let source = format!("color=c=black:s={w}x{h}:r=30:d=0.2");
    let args = encoder_args(encoder, codec, w, h);
    Command::new(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error"])
        .args(&args.global)
        .args(["-f", "lavfi", "-i", &source, "-frames:v", "2"])
        .args(&args.output)
        .args(["-f", "null", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Первый работающий аппаратный кодировщик, иначе программный. `LOOPVIZ_ENCODER` задаёт кодировщик явно.
pub fn pick_encoder(ffmpeg: &Path, codec: Codec, w: u32, h: u32) -> String {
    if let Some(forced) = std::env::var("LOOPVIZ_ENCODER").ok().filter(|s| !s.trim().is_empty()) {
        return forced;
    }
    hardware_candidates(codec)
        .into_iter()
        .find(|name| encoder_works(ffmpeg, name, codec, w, h))
        .unwrap_or_else(|| if codec == Codec::H264 { "libx264" } else { "libx265" }.to_string())
}

pub fn headless_device() -> Result<(wgpu::Device, wgpu::Queue, String), String> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor { backends: wgpu::Backends::from_env().unwrap_or(wgpu::Backends::all()), ..Default::default() });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::from_env().unwrap_or(wgpu::PowerPreference::HighPerformance),
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .map_err(|e| format!("нет GPU: {e}"))?;
    let info = adapter.get_info();
    let (d, q) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).map_err(|e| e.to_string())?;
    Ok((d, q, format!("{} ({:?})", info.name, info.backend)))
}

/// Запускает экспорт в отдельном потоке. События приходят в `events`, `cancel` останавливает работу.
pub fn spawn(config: ExportConfig, events: mpsc::Sender<ExportEvent>, cancel: Arc<AtomicBool>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let tx = events.clone();
        match run(config, &events, &cancel) {
            Ok(true) => {}
            Ok(false) => {
                let _ = tx.send(ExportEvent::Cancelled);
            }
            Err(e) => {
                let _ = tx.send(ExportEvent::Failed(e));
            }
        }
    })
}

/// Возвращает false, если экспорт отменили.
pub fn run(config: ExportConfig, events: &mpsc::Sender<ExportEvent>, cancel: &AtomicBool) -> Result<bool, String> {
    let started = Instant::now();
    let (w, h) = (config.width & !1, config.height & !1);
    let total = config.spec.timeline.total_duration();
    let frames = (total * config.fps as f32).round().max(1.0) as u32;
    let ffmpeg = resolve_ffmpeg()?;
    let encoder = pick_encoder(&ffmpeg, config.codec, w, h);
    let _ = events.send(ExportEvent::Started { encoder: encoder.clone(), frames });

    // Звук: фрагмент, склеенный до длины ролика, во временный WAV.
    let wav = std::env::temp_dir().join(format!("loopviz-export-{}.wav", std::process::id()));
    let tl = &config.spec.timeline;
    let has_audio = match &config.clip {
        Some(clip) => {
            audio::write_wav(&wav, &audio::loop_track(clip, tl.fragment.start_sec, tl.fragment.end_sec, total), clip.sample_rate)?;
            true
        }
        None => false,
    };
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _cleanup = Cleanup(wav.clone());

    let fonts = Arc::new(Fonts::builtin());
    let mut scene = SceneBuilder::new(fonts.clone())?;
    let (device, queue, _) = headless_device()?;
    let mut renderer = FrameRenderer::new(&device, &fonts)?;

    let enc = encoder_args(&encoder, config.codec, w, h);
    let mut args: Vec<String> = ["-hide_banner", "-loglevel", "warning", "-nostats", "-y"].map(String::from).to_vec();
    args.extend(enc.global);
    args.extend(["-f", "rawvideo", "-pix_fmt", "yuv420p", "-color_range", "tv", "-colorspace", "bt709"].map(String::from));
    args.extend(["-s".into(), format!("{w}x{h}"), "-r".into(), config.fps.to_string(), "-i".into(), "pipe:0".into()]);
    if has_audio {
        args.extend(["-i".into(), wav.display().to_string(), "-map".into(), "0:v:0".into(), "-map".into(), "1:a:0".into()]);
    }
    args.extend(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"].map(String::from));
    args.extend(enc.output);
    if has_audio {
        args.extend(["-c:a", "aac", "-b:a", "320k", "-shortest"].map(String::from));
    }
    args.extend(["-movflags", "+faststart", "-f", "mp4"].map(String::from));
    args.push(config.output.display().to_string());
    let mut child = Command::new(&ffmpeg).args(&args).stdin(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("ffmpeg: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("нет stdin у ffmpeg")?;
    let (ftx, frx) = mpsc::sync_channel::<Vec<u8>>(4);
    let writer = std::thread::spawn(move || -> Result<(), String> {
        for frame in frx {
            stdin.write_all(&frame).map_err(|e| format!("ffmpeg перестал принимать кадры: {e}"))?;
        }
        Ok(())
    });

    let row = w.div_ceil(256) * 256;
    let yuv_h = h * 3 / 2;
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
    let take = |slot: usize, idx: wgpu::SubmissionIndex| -> Vec<u8> {
        let slice = staging[slot].slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::Wait { submission_index: Some(idx), timeout: None });
        let data = slice.get_mapped_range();
        let mut frame = Vec::with_capacity((w * yuv_h) as usize);
        for y in 0..yuv_h as usize {
            frame.extend_from_slice(&data[y * row as usize..y * row as usize + w as usize]);
        }
        drop(data);
        staging[slot].unmap();
        frame
    };

    let mut pending: Option<(usize, wgpu::SubmissionIndex)> = None;
    let mut cancelled = false;
    let mut failure = None;
    for i in 0..frames {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        let t = i as f32 / config.fps as f32;
        let frame = scene.build(&config.spec, t, w, h);
        if let Some((slot, e)) = scene.errors.iter().next() {
            failure = Some(format!("модуль слота «{}» упал: {e}", slot.label()));
            break;
        }
        let mut encoder = device.create_command_encoder(&Default::default());
        renderer.render_scene(&device, &queue, &mut encoder, &frame);
        let overlay = renderer.overlay_view(&frame).cloned();
        let comp = renderer.comp.as_mut().unwrap();
        comp.finish_to_out(&device, &queue, &mut encoder, &frame.theme, &frame.post, t, overlay.as_ref());
        comp.pack_yuv(&device, &mut encoder);
        let slot = (i % 2) as usize;
        encoder.copy_texture_to_buffer(
            comp.yuv.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &staging[slot], layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } },
            wgpu::Extent3d { width: w, height: yuv_h, depth_or_array_layers: 1 },
        );
        let idx = queue.submit([encoder.finish()]);
        if let Some((prev, prev_idx)) = pending.take() {
            if ftx.send(take(prev, prev_idx)).is_err() {
                break;
            }
        }
        pending = Some((slot, idx));
        if i % 15 == 0 || i + 1 == frames {
            let _ = events.send(ExportEvent::Progress { frame: i + 1, frames, fps: (i + 1) as f32 / started.elapsed().as_secs_f32() });
        }
    }
    if !cancelled && failure.is_none() {
        if let Some((prev, prev_idx)) = pending.take() {
            let _ = ftx.send(take(prev, prev_idx));
        }
    }
    drop(ftx);
    let wrote = writer.join().map_err(|_| "поток записи упал")?;
    if cancelled || failure.is_some() {
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_file(&config.output);
        return match failure {
            Some(e) => Err(e),
            None => Ok(false),
        };
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    wrote?;
    if !out.status.success() {
        return Err(format!("ffmpeg: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("ошибка")));
    }
    let _ = events.send(ExportEvent::Done { path: config.output.clone(), seconds: started.elapsed().as_secs_f32(), encoder });
    Ok(true)
}

/// Один кадр в RGBA8 (sRGB) без кодирования: для проверок и миниатюр.
pub fn render_rgba(device: &wgpu::Device, queue: &wgpu::Queue, renderer: &mut FrameRenderer, frame: &crate::frame::FrameDraw) -> Vec<u8> {
    let mut encoder = device.create_command_encoder(&Default::default());
    renderer.render_scene(device, queue, &mut encoder, frame);
    let overlay = renderer.overlay_view(frame).cloned();
    let comp = renderer.comp.as_mut().unwrap();
    comp.finish_to_out(device, queue, &mut encoder, &frame.theme, &frame.post, frame.t, overlay.as_ref());
    queue.submit([encoder.finish()]);
    let (w, h) = (comp.w, comp.h);
    let row = (w * 4).div_ceil(256) * 256;
    let buf = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
    let mut enc = device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        comp.out.as_image_copy(),
        wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    queue.submit([enc.finish()]);
    let slice = buf.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let data = slice.get_mapped_range();
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h as usize {
        out.extend_from_slice(&data[y * row as usize..y * row as usize + w as usize * 4]);
    }
    out
}
