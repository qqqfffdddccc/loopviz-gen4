//! Рендер LoopViz на wgpu: слои модов (шейдеры и vello), compositor с bloom и зерном, сборка кадров, экспорт.

pub mod compose;
pub mod export;
pub mod frame;
pub mod painter;
pub mod renderer;
pub mod scene;
pub mod shader;

pub use wgpu;
