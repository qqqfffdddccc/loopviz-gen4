//! Хост модов v2 на QuickJS (rquickjs). Мод: `manifest.json` + `index.js` (ES-модуль, `export default defineMod({...})`).
//! Кадр передаётся в JS строкой JSON раз за кадр, обратно приходят либо значения uniform, либо список команд рисования.

use std::path::Path;
use std::sync::Arc;

use rquickjs::{CatchResultExt, Context, Function, Module, Object, Runtime};
use serde::Deserialize;

use crate::painter::Fonts;

const PRELUDE: &str = include_str!("modhost/prelude.js");

#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(rename = "apiVersion")]
    pub api_version: u32,
    pub entry: String,
}

#[derive(Deserialize, Debug)]
pub struct ModInfo {
    #[allow(dead_code)]
    pub slot: String,
    pub kind: String,
    pub params: serde_json::Value,
    pub fragment: Option<String>,
    /// Пары [имя, тип] в порядке объявления.
    pub uniforms: Vec<(String, String)>,
}

pub struct ModHost {
    _rt: Runtime,
    ctx: Context,
}

fn js_err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl ModHost {
    pub fn new(fonts: Arc<Fonts>) -> Result<ModHost, String> {
        let rt = Runtime::new().map_err(js_err)?;
        let ctx = Context::full(&rt).map_err(js_err)?;
        ctx.with(|c| -> Result<(), String> {
            let measure = Function::new(c.clone(), move |font: String, size: f64, text: String| -> f64 {
                fonts.measure(&font, size as f32, &text) as f64
            })
            .map_err(js_err)?;
            c.globals().set("__measure", measure).map_err(js_err)?;
            c.eval::<(), _>(PRELUDE).catch(&c).map_err(js_err)?;
            Ok(())
        })?;
        Ok(ModHost { _rt: rt, ctx })
    }

    /// Читает манифест и entry из папки мода, выполняет модуль и регистрирует его под ключом `key`.
    pub fn load(&self, key: &str, dir: &Path) -> Result<(Manifest, ModInfo), String> {
        let manifest: Manifest = serde_json::from_str(
            &std::fs::read_to_string(dir.join("manifest.json")).map_err(|e| format!("manifest.json: {e}"))?,
        )
        .map_err(|e| format!("manifest.json: {e}"))?;
        let source = std::fs::read_to_string(dir.join(&manifest.entry)).map_err(|e| format!("{}: {e}", manifest.entry))?;
        let info = self.ctx.with(|c| -> Result<String, String> {
            let declared = Module::declare(c.clone(), key, source).catch(&c).map_err(js_err)?;
            let (module, promise) = declared.eval().catch(&c).map_err(js_err)?;
            promise.finish::<()>().catch(&c).map_err(js_err)?;
            let def: Object = module.get("default").catch(&c).map_err(js_err)?;
            let register: Function = c.globals().get("__register").map_err(js_err)?;
            register.call((key, def)).catch(&c).map_err(js_err)
        })?;
        let info: ModInfo = serde_json::from_str(&info).map_err(|e| e.to_string())?;
        Ok((manifest, info))
    }

    /// Неизменные части кадра (например, пики волны): один раз на ролик.
    pub fn set_static(&self, json: &str) -> Result<(), String> {
        self.call_unit("__setStatic", json)
    }

    pub fn set_frame(&self, frame_json: &str) -> Result<(), String> {
        self.call_unit("__setFrame", frame_json)
    }

    fn call_unit(&self, name: &str, arg: &str) -> Result<(), String> {
        self.ctx.with(|c| {
            let f: Function = c.globals().get(name).map_err(js_err)?;
            f.call::<_, ()>((arg,)).catch(&c).map_err(js_err)
        })
    }

    fn call_mod(&self, name: &str, key: &str, params: &str, w: u32, h: u32) -> Result<String, String> {
        self.ctx.with(|c| {
            let f: Function = c.globals().get(name).map_err(js_err)?;
            f.call::<_, String>((key, params, w, h)).catch(&c).map_err(js_err)
        })
    }

    /// Значения uniform шейдерного мода (JSON-объект).
    pub fn update(&self, key: &str, params: &str, w: u32, h: u32) -> Result<String, String> {
        self.call_mod("__update", key, params, w, h)
    }

    /// Список команд рисования 2D-мода (JSON-массив).
    pub fn draw(&self, key: &str, params: &str, w: u32, h: u32) -> Result<String, String> {
        self.call_mod("__draw", key, params, w, h)
    }
}
