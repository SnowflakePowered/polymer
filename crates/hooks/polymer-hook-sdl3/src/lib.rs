//! SDL3 virtual gamepad injection.
#![allow(unsafe_code)]
#![cfg(any(windows, unix))]

mod api;
mod install;

#[cfg(target_os = "windows")]
pub use install::PolymerInstallSdl3Hook;
#[cfg(unix)]
pub use install::SDL_DYNAPI_entry;
