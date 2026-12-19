//! Early-process OpenGL presentation hooks.
#![cfg(any(windows, target_os = "linux"))]
#![allow(unsafe_code)]

#[cfg(target_os = "linux")]
mod egl;
#[cfg(target_os = "linux")]
mod glx;
#[cfg(windows)]
mod hooks;
#[cfg(windows)]
mod install;

#[cfg(windows)]
use windows_sys::Win32::Foundation::E_FAIL;

#[cfg(windows)]
polymer_hook::export_hook_entrypoints! {
    #[log_file = polymer_hook::config::OPENGL_LOG_FILE]
    PolymerInstallOpenGlHook => {
        if polymer_hook::config::require_swapchain().is_err() {
            return windows_sys::Win32::Foundation::E_INVALIDARG;
        }
        crate::hooks::HookInstallation::install().map_or(E_FAIL, |_| 0)
    };
    PolymerUninstallOpenGlHook =>
        crate::hooks::HookInstallation::uninstall().map_or(E_FAIL, |()| 0);
}
