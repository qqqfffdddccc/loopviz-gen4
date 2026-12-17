//! Каждый встроенный модуль загружается в хост и отрабатывает на нескольких кадрах без ошибок.

use std::sync::Arc;

use loopviz_core::frame::{self, FrameContext, Size};
use loopviz_core::midi::{MidiModel, MidiQuery, NoteEvent, TrackInfo};
use loopviz_core::theme::ThemeSettings;
use loopviz_core::timeline::Timeline;
use loopviz_mods::builtin::BUILTINS;
use loopviz_mods::fonts::Fonts;
use loopviz_mods::host::{Manifest, ModHost, SlotOutput, API_VERSION};

fn midi() -> MidiQuery {
    let notes: Vec<NoteEvent> = (0..40)
        .map(|i| NoteEvent { pitch: 48 + (i * 7 % 24) as u8, velocity: 0.8, start: i as f32 * 0.2, end: i as f32 * 0.2 + 0.4, track: 0 })
        .collect();
    let model = MidiModel { tracks: vec![TrackInfo { index: 0, name: "T".into(), note_count: notes.len(), selected: true }], notes, tempo: None, time_signature: None };
    MidiQuery::new(&model, 0.0)
}

#[test]
fn all_sixteen_builtins_are_embedded() {
    assert_eq!(BUILTINS.len(), 16);
}

#[test]
fn builtins_load_and_render() {
    let fonts = Arc::new(Fonts::builtin());
    let host = ModHost::new(fonts).unwrap();
    host.set_static(&vec![0.1; 256]).unwrap();
    let theme = ThemeSettings::default().build();
    let tl = Timeline::default();
    let q = midi();
    for b in BUILTINS {
        let manifest: Manifest = serde_json::from_str(b.manifest).unwrap();
        assert_eq!(manifest.api_version, API_VERSION, "{}", b.id);
        let info = host.load(b.id, b.source).unwrap_or_else(|e| panic!("{}: {e}", b.id));
        let params = serde_json::Value::Object(info.defaults()).to_string();
        for i in 0..5 {
            let ctx = FrameContext { analysis: None, midi: Some(&q), timeline: &tl, theme: &theme, size: Size { w: 540, h: 960, dpr: 1.0 } };
            let t = i as f32 * 0.37;
            let audio = frame::sample_at(&ctx, t);
            let f = frame::build(t, &ctx, &audio);
            host.set_frame(&serde_json::to_string(&f).unwrap()).unwrap();
            match host.run(b.id, &info, &params, 540, 400, &theme).unwrap_or_else(|e| panic!("{} кадр {i}: {e}", b.id)) {
                SlotOutput::Shader { uniforms, .. } => assert!(!uniforms.is_empty()),
                SlotOutput::Draw(list) => assert!(!list.items.is_empty(), "{}: пустой кадр {i}", b.id),
            }
        }
    }
}

#[test]
fn uniform_arrays_use_std140_stride() {
    let p = loopviz_mods::shader::ShaderProgram::compile("void main() { gl_FragColor = vec4(uA[1]); }", &[("uA".into(), "float[4]".into())]).unwrap();
    // Массивы уходят в storage-буфер: там шаг 4 байта допустим.
    assert!(p.wgsl.contains("var<storage"), "{}", p.wgsl);
    let f = p.array_fields.iter().find(|f| f.name == "uA").unwrap();
    assert_eq!(f.array, Some(4));
    let (_, arrays) = p.pack(&serde_json::json!({ "uA": [1.0, 2.0, 3.0, 4.0] }), &loopviz_core::theme::ThemeSettings::default().build(), 1.0);
    assert_eq!(f32::from_le_bytes(arrays[f.offset as usize + 4..f.offset as usize + 8].try_into().unwrap()), 2.0);
}

#[test]
fn overlay_draws_logo_from_image_param() {
    use loopviz_mods::drawlist::Item;
    let dir = std::env::temp_dir().join(format!("loopviz-logo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("logo.png");
    image::RgbaImage::from_pixel(40, 20, image::Rgba([255, 0, 0, 255])).save(&path).unwrap();
    let host = ModHost::new(Arc::new(Fonts::builtin())).unwrap();
    let b = BUILTINS.iter().find(|b| b.id == "overlay-text").unwrap();
    let info = host.load("o", b.source).unwrap();
    let mut params = info.defaults();
    params.insert("logo".into(), serde_json::json!(path.display().to_string()));
    let theme = ThemeSettings::default().build();
    let tl = Timeline::default();
    let ctx = FrameContext { analysis: None, midi: None, timeline: &tl, theme: &theme, size: Size { w: 1080, h: 1920, dpr: 1.0 } };
    let audio = frame::sample_at(&ctx, 0.0);
    host.set_frame(&serde_json::to_string(&frame::build(0.0, &ctx, &audio)).unwrap()).unwrap();
    let SlotOutput::Draw(list) = host.run("o", &info, &serde_json::Value::Object(params).to_string(), 1080, 1920, &theme).unwrap() else { panic!() };
    let img = list.items.iter().find_map(|i| if let Item::Image { image, rect, .. } = i { Some((image.width, rect.width() / rect.height())) } else { None });
    assert_eq!(img.map(|i| i.0), Some(40));
    assert!((img.unwrap().1 - 2.0).abs() < 1e-6);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn example_mods_load_and_run() {
    let host = ModHost::new(Arc::new(Fonts::builtin())).unwrap();
    host.set_static(&vec![0.1; 256]).unwrap();
    let theme = ThemeSettings::default().build();
    let tl = Timeline::default();
    let ctx = FrameContext { analysis: None, midi: None, timeline: &tl, theme: &theme, size: Size { w: 540, h: 960, dpr: 1.0 } };
    let audio = frame::sample_at(&ctx, 0.3);
    host.set_frame(&serde_json::to_string(&frame::build(0.3, &ctx, &audio)).unwrap()).unwrap();
    for (name, src) in [
        ("example-glow-orb", include_str!("../../../examples/mods/example-glow-orb/index.js")),
        ("example-bars", include_str!("../../../examples/mods/example-bars/index.js")),
        ("kick-tunnel", include_str!("../../../examples/mods/kick-tunnel/index.js")),
    ] {
        let info = host.load(name, src).unwrap_or_else(|e| panic!("{name}: {e}"));
        let params = serde_json::Value::Object(info.defaults()).to_string();
        host.run(name, &info, &params, 540, 400, &theme).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}
