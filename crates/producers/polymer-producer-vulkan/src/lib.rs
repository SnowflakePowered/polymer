//! Native Vulkan swapchain presentation and external-memory sharing.
//!
//! Unsafe Vulkan calls are contained in this backend instead of leaking into
//! the API-neutral Polymer crates.

#[cfg(windows)]
mod d3d12_interop;
#[cfg(any(windows, target_os = "linux"))]
mod device;
#[cfg(any(windows, target_os = "linux"))]
mod image_ring;
#[cfg(any(windows, target_os = "linux"))]
pub mod swapchain;
#[cfg(any(windows, target_os = "linux"))]
mod timeline;

#[cfg(any(windows, target_os = "linux"))]
pub use device::{ExternalDevice, SetDeviceLoaderData};
#[cfg(any(windows, target_os = "linux"))]
pub use image_ring::{ExportImageRing, ExportImageRingDesc, ExportImageSlot};
#[cfg(any(windows, target_os = "linux"))]
pub use timeline::ExportTimelineSemaphore;

pub const BACKEND_NAME: &str = "vulkan";
