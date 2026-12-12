//! D3D12 stream receiving and swapchain composition.

pub mod compositor;
mod surface;

pub use compositor::{D3d12Compositor, D3d12RenderPass, ShaderStage};
