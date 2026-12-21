//! SDL2 virtual gamepad injection.
#![cfg(any(windows, target_os = "linux"))]
#![allow(unsafe_code)]

mod api;
mod install;

#[cfg(windows)]
pub use install::PolymerInstallSdl2Hook;
#[cfg(target_os = "linux")]
pub use install::SDL_DYNAPI_entry;
