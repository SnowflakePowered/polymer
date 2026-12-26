//! Shader presets over guest screens on a Vulkan device of Polymer's own,
//! presented through the same surface-control layers as unshaded screens.
mod gpu;
mod presenter;
mod stage;

pub(crate) use gpu::Gpu;
pub(crate) use presenter::{Member, Shaded};
pub use stage::ShaderStage;
