//! Runs plugin-provided JavaScript hooks inside the guest process.
#![allow(unsafe_code)]
#![cfg(any(
    windows,
    target_os = "macos",
    target_os = "linux",
    target_os = "android"
))]

#[cfg(target_os = "android")]
pub mod android;
mod api;
mod engine;
mod interceptor;
mod native;
mod platform;
mod relay;

use polymer_hook::config;
use std::path::Path;

pub struct Scripts;

impl Scripts {
    #[cfg(not(target_os = "android"))]
    extern "C" fn install() {
        let Some(directory) = std::env::var_os(config::HOOK_SCRIPTS) else {
            return;
        };
        Self::run(Path::new(&directory));
    }

    /// Starts every script in `directory`, in name order.
    pub fn run(directory: &Path) {
        polymer_hook::telemetry::init_file_tracing(config::log_file(config::SCRIPT_LOG_FILE));
        let mut scripts = std::fs::read_dir(directory)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .collect::<Vec<_>>();
        scripts.sort();
        for script in scripts {
            let name = script
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let started = std::fs::read_to_string(&script)
                .map_err(|error| error.to_string())
                .and_then(|source| {
                    engine::Engine::start(name.clone(), source).map_err(|error| error.to_string())
                });
            match started {
                Ok(()) => tracing::debug!("started hook script {name}"),
                Err(error) => tracing::warn!("failed to start hook script {name}: {error}"),
            }
        }
    }
}

#[cfg(windows)]
#[unsafe(no_mangle)]
pub extern "system" fn PolymerInstallScriptHook() -> windows_sys::core::HRESULT {
    Scripts::install();
    0
}

#[cfg(target_os = "macos")]
#[used]
#[unsafe(link_section = "__DATA,__mod_init_func")]
static INITIALIZE: extern "C" fn() = Scripts::install;

#[cfg(target_os = "linux")]
#[used]
#[unsafe(link_section = ".init_array")]
static INITIALIZE: extern "C" fn() = Scripts::install;
