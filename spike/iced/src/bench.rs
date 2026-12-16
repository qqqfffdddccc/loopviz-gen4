//! `--bench`: стоимость шейдера HALO SUN без окна. Рендер в текстуру заданного размера,
//! с чтением кадра в память (как при экспорте в ffmpeg) и без него.

use std::time::Instant;

use iced::wgpu;
use iced::widget::shader::Pipeline as _;

use crate::sky::{SkyPipeline, Uniforms};

pub fn run() {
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
    println!("[bench] adapter: {} ({:?})", info.name, info.backend);
    let (device, queue) = iced::futures::executor::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        .expect("нет устройства");
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let pipeline = SkyPipeline::new(&device, &queue, format);

    for &(w, h) in &[(466u32, 828u32), (1080, 1920)] {
        for readback in [false, true] {
            let frames = 300;
            let (ms, fps) = bench(&device, &queue, &pipeline, format, w, h, frames, readback);
            println!(
                "[bench] {w}x{h} readback={readback}: {ms:.2} ms/кадр, {fps:.0} к/с ({frames} кадров)"
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn bench(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipeline: &SkyPipeline,
    format: wgpu::TextureFormat,
    w: u32,
    h: u32,
    frames: u32,
    readback: bool,
) -> (f64, f64) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let row = (w * 4).div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (row * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut sink = 0u64;
    let mut run = |i: u32| {
        let u = demo_uniforms(i as f32 / 60.0, w as f32 / h as f32);
        let mut encoder = device.create_command_encoder(&Default::default());
        pipeline.render_offscreen(queue, &mut encoder, &view, &u);
        if readback {
            encoder.copy_texture_to_buffer(
                texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
                },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
        }
        queue.submit([encoder.finish()]);
        if readback {
            let slice = buffer.slice(..);
            slice.map_async(wgpu::MapMode::Read, |_| {});
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            sink += slice.get_mapped_range()[(i as usize * 4) % 1024] as u64;
            buffer.unmap();
        }
    };
    for i in 0..20 {
        run(i);
    }
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let start = Instant::now();
    for i in 0..frames {
        run(i);
    }
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let secs = start.elapsed().as_secs_f64();
    std::hint::black_box(sink);
    (secs * 1000.0 / frames as f64, frames as f64 / secs)
}

/// Типичные значения на ударе: две ударные волны, кик 0.8.
fn demo_uniforms(t: f32, aspect: f32) -> Uniforms {
    let accent = crate::sky::oklch_to_linear(0.78, 0.09, 235.0);
    let glow = crate::sky::oklch_to_linear(0.913, 0.1134, 235.0);
    let theta = (t / 6.15).fract() * std::f32::consts::TAU;
    Uniforms {
        a: [theta, 0.8, 0.1, 0.22],
        b: [1.0, 1.1, 0.6, 0.35],
        c: [1.6, 0.05, 0.4, 0.6],
        d: [2.0, 0.009, 0.64, aspect],
        accent: [accent[0], accent[1], accent[2], 0.0],
        glow: [glow[0], glow[1], glow[2], 0.0],
        sw_r: [0.15, 0.35, 0.0, 0.0],
        sw_w: [0.01, 0.02, 0.0, 0.0],
        sw_a: [0.8, 0.4, 0.0, 0.0],
    }
}
