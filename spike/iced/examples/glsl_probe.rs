//! Проверка: примет ли naga (фронтенд GLSL, через который wgpu читает GLSL) шейдер в том виде,
//! в каком его пишут модули и моды LoopViz для three.js `ShaderMaterial`.
//!
//! `cargo run --release --example glsl_probe -- probe/halo-three.frag`
//!
//! A: как есть, с заголовком в духе three.js (WebGL2 -> `#version 450`).
//! B: после механической переделки: свободные `uniform` собираются в блок std140, `varying` получает location.

use naga::front::glsl::{Frontend, Options};
use naga::valid::{Capabilities, ValidationFlags, Validator};
use naga::ShaderStage;

fn main() {
    let path = std::env::args().nth(1).expect("путь к .frag");
    let body = std::fs::read_to_string(&path).unwrap();

    let a = format!(
        "#version 450\nprecision highp float;\n#define varying in\nlayout(location = 0) out vec4 pc_fragColor;\n#define gl_FragColor pc_fragColor\n{body}"
    );
    report("A (как в three.js)", &a);

    let b = rewrite(&body);
    report("B (uniform-блок + location)", &b);
}

fn report(name: &str, src: &str) {
    let mut frontend = Frontend::default();
    match frontend.parse(&Options::from(ShaderStage::Fragment), src) {
        Err(errors) => {
            println!("{name}: GLSL не разобран, ошибок {}", errors.errors.len());
            for e in errors.errors.iter().take(4) {
                println!("  - {}", e.kind);
            }
        }
        Ok(module) => match Validator::new(ValidationFlags::all(), Capabilities::all()).validate(&module) {
            Err(e) => println!("{name}: разобран, но не прошёл валидацию: {e}"),
            Ok(info) => {
                let wgsl = naga::back::wgsl::write_string(&module, &info, naga::back::wgsl::WriterFlags::empty()).unwrap();
                println!("{name}: OK, WGSL {} строк", wgsl.lines().count());
            }
        },
    }
}

/// Механическая переделка, которую пришлось бы делать загрузчику модов.
fn rewrite(body: &str) -> String {
    let mut uniforms = Vec::new();
    let mut defines = String::new();
    let mut rest = String::new();
    for line in body.lines() {
        let t = line.trim();
        if let Some(decl) = t.strip_prefix("uniform ") {
            let decl = decl.trim_end_matches(';');
            // Массивы float в std140 занимают 16 байт на элемент: для прототипа это неважно.
            if decl.starts_with("sampler") {
                rest.push_str(line);
            } else {
                uniforms.push(format!("  {decl};"));
            }
        } else if t.starts_with("#define") {
            // Размеры массивов в блоке берутся из #define, поэтому они поднимаются выше блока.
            defines.push_str(line);
            defines.push('\n');
        } else if let Some(v) = t.strip_prefix("varying ") {
            rest.push_str(&format!("layout(location = 0) in {v}"));
        } else {
            rest.push_str(line);
        }
        rest.push('\n');
    }
    format!(
        "#version 450\nlayout(location = 0) out vec4 pc_fragColor;\n#define gl_FragColor pc_fragColor\n{defines}layout(set = 0, binding = 0) uniform U {{\n{}\n}};\n{rest}",
        uniforms.join("\n")
    )
}
