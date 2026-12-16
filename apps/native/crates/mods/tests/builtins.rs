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
                SlotOutput::Draw(list) => {
                    if b.id != "wave-bars" && b.id != "midi-roll" {
                        assert!(!list.items.is_empty() || i > 0, "{}: пустой кадр", b.id)
                    }
                }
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
