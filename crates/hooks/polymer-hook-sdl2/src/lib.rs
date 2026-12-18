//! SDL2 virtual gamepad injection.
#![cfg(windows)]
#![allow(unsafe_code)]

mod api;
mod install;

pub use install::PolymerInstallSdl2Hook;
