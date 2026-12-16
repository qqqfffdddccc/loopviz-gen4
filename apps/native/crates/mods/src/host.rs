//! Хост модов на QuickJS (rquickjs). Мод: `manifest.json` + `index.js` (ES-модуль, `export default defineMod({...})`).
//! Хост живёт в одном потоке (QuickJS не Send): превью — в потоке интерфейса, экспорт — в своём потоке со своим хостом.

use std::sync::Arc;

use loopviz_core::layout::Slot;
use loopviz_core::theme::Theme;
use rquickjs::{CatchResultExt, Context, Function, Module, Object, Runtime};
use serde::Deserialize;

use crate::drawlist::DrawList;
use crate::fonts::Fonts;
use crate::shader::ShaderProgram;

const PRELUDE: &str = include_str!("prelude.js");

#[derive(Deserialize, Debug, Clone)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(rename = "apiVersion")]
    pub api_version: u32,
    #[serde(default = "default_entry")]
    pub entry: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

fn default_entry() -> String {
    "index.js".into()
}

pub const API_VERSION: u32 = 2;

#[derive(Deserialize)]
struct InfoIn {
    slot: String,
    kind: String,
    params: serde_json::Value,
    fragment: Option<String>,
    uniforms: Vec<(String, String)>,
}

/// Что известно о загруженном моде.
#[derive(Clone, Debug)]
pub struct ModInfo {
    pub slot: Slot,
    /// Схема параметров в порядке объявления: { key: { kind, label, default, ... } }.
    pub params: serde_json::Value,
    pub program: Option<Arc<ShaderProgram>>,
}

impl ModInfo {
    /// Значения параметров по умолчанию.
    pub fn defaults(&self) -> serde_json::Map<String, serde_json::Value> {
        self.params
            .as_object()
            .map(|o| o.iter().map(|(k, spec)| (k.clone(), spec.get("default").cloned().unwrap_or(serde_json::Value::Null))).collect())
            .unwrap_or_default()
    }
}

/// Результат мода за кадр.
pub enum SlotOutput {
    Shader { program: Arc<ShaderProgram>, uniforms: Vec<u8>, arrays: Vec<u8> },
    Draw(DrawList),
}

pub struct ModHost {
    _rt: Runtime,
    ctx: Context,
    pub fonts: Arc<Fonts>,
    pub images: Arc<crate::images::ImageStore>,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl ModHost {
    pub fn new(fonts: Arc<Fonts>) -> Result<ModHost, String> {
        let rt = Runtime::new().map_err(err)?;
        // Защита от зависшего мода: ограничение памяти и стека.
        rt.set_memory_limit(256 << 20);
        rt.set_max_stack_size(4 << 20);
        let ctx = Context::full(&rt).map_err(err)?;
        let f = fonts.clone();
        let images = Arc::new(crate::images::ImageStore::default());
        let im = images.clone();
        ctx.with(|c| -> Result<(), String> {
            let measure = Function::new(c.clone(), move |font: String, size: f64, text: String| -> f64 { f.measure(&font, size as f32, &text) as f64 }).map_err(err)?;
            c.globals().set("__measure", measure).map_err(err)?;
            let size = Function::new(c.clone(), move |src: String| -> Option<Vec<u32>> { im.get(&src).map(|i| vec![i.width, i.height]) }).map_err(err)?;
            c.globals().set("__imageSize", size).map_err(err)?;
            c.eval::<(), _>(PRELUDE).catch(&c).map_err(err)?;
            Ok(())
        })?;
        Ok(ModHost { _rt: rt, ctx, fonts, images })
    }

    /// Выполняет модуль и регистрирует его под ключом. Слот берётся из кода мода и сверяется с ожидаемым.
    pub fn load(&self, key: &str, source: &str) -> Result<ModInfo, String> {
        let info = self.ctx.with(|c| -> Result<String, String> {
            let declared = Module::declare(c.clone(), key, source).catch(&c).map_err(err)?;
            let (module, promise) = declared.eval().catch(&c).map_err(err)?;
            promise.finish::<()>().catch(&c).map_err(err)?;
            let def: Object = module.get("default").catch(&c).map_err(|e| format!("нет default-экспорта: {e}"))?;
            let register: Function = c.globals().get("__register").map_err(err)?;
            register.call((key, def)).catch(&c).map_err(err)
        })?;
        let info: InfoIn = serde_json::from_str(&info).map_err(err)?;
        let slot = Slot::from_id(&info.slot).ok_or_else(|| format!("неизвестный слот «{}»", info.slot))?;
        let program = match info.kind.as_str() {
            "shader" => Some(Arc::new(ShaderProgram::compile(info.fragment.as_deref().unwrap_or(""), &info.uniforms).map_err(|e| format!("шейдер: {e}"))?)),
            _ => None,
        };
        Ok(ModInfo { slot, params: info.params, program })
    }

    pub fn unload(&self, key: &str) {
        let _ = self.call_unit("__unregister", key);
    }

    fn call_unit(&self, name: &str, arg: &str) -> Result<(), String> {
        self.ctx.with(|c| {
            let f: Function = c.globals().get(name).map_err(err)?;
            f.call::<_, ()>((arg,)).catch(&c).map_err(err)
        })
    }

    /// Неизменные части кадра (пики волны): один раз при смене аудио.
    pub fn set_static(&self, peaks: &[f32]) -> Result<(), String> {
        self.call_unit("__setStatic", &serde_json::json!({ "peaks": peaks }).to_string())
    }

    /// Кадр для всех модов этого хоста.
    pub fn set_frame(&self, frame_json: &str) -> Result<(), String> {
        self.call_unit("__setFrame", frame_json)
    }

    fn call_mod(&self, name: &str, key: &str, params: &str, w: u32, h: u32) -> Result<String, String> {
        self.ctx.with(|c| {
            let f: Function = c.globals().get(name).map_err(err)?;
            f.call::<_, String>((key, params, w, h)).catch(&c).map_err(err)
        })
    }

    /// Запускает мод на текущем кадре.
    pub fn run(&self, key: &str, info: &ModInfo, params_json: &str, w: u32, h: u32, theme: &Theme) -> Result<SlotOutput, String> {
        match &info.program {
            Some(program) => {
                let values = self.call_mod("__update", key, params_json, w, h)?;
                let values: serde_json::Value = serde_json::from_str(&values).map_err(err)?;
                let (uniforms, arrays) = program.pack(&values, theme, w as f32 / h.max(1) as f32);
                Ok(SlotOutput::Shader { program: program.clone(), uniforms, arrays })
            }
            None => {
                let t0 = std::time::Instant::now();
                let json = self.call_mod("__draw", key, params_json, w, h)?;
                let t1 = std::time::Instant::now();
                // Числа путей читаются из Float64Array как срез памяти.
                let nums: Vec<f64> = self.ctx.with(|c| -> Result<Vec<f64>, String> {
                    let arr: rquickjs::TypedArray<f64> = c.globals().get("__drawNums").map_err(err)?;
                    // SAFETY: пока срез жив, JS не выполняется: данные сразу копируются.
                    Ok(unsafe { arr.as_slice() }.to_vec())
                })?;
                let list = DrawList::parse(&json, &nums, &self.fonts, &self.images)?;
                if std::env::var_os("LOOPVIZ_PROFILE").is_some() {
                    eprintln!("[profile] {key}: JS {:.2} мс, JSON {} КБ, разбор {:.2} мс", (t1 - t0).as_secs_f64() * 1e3, json.len() / 1024, t1.elapsed().as_secs_f64() * 1e3);
                }
                Ok(SlotOutput::Draw(list))
            }
        }
    }
}
