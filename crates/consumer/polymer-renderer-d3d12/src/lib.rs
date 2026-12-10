//! D3D12 rendering backend.
#![cfg(windows)]
mod d3d12;
pub mod egui;
pub mod renderer;
pub use egui::D3d12EguiPainter;
pub use renderer::{D3d12Compositor, D3d12RenderPass, ShaderStage};
