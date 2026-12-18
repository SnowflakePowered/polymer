//! Fixed OpenGL swapchains, exported through EXT memory objects and semaphores.
#![cfg(any(windows, target_os = "linux"))]
#![allow(unsafe_code)]

#[cfg(windows)]
mod interop;
mod swapchain;
#[cfg(windows)]
mod timeline;

#[cfg(target_os = "linux")]
pub use swapchain::glx::GlxSwapchain;
#[cfg(windows)]
pub use swapchain::wgl::WglSwapchain;
#[cfg(windows)]
pub use swapchain::{after_delete_context, before_delete_context};

pub const BACKEND_NAME: &str = "opengl";
