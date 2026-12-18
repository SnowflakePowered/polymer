//! Synthetic XInput pads backed by Polymer's projected controllers.
#![cfg(windows)]
#![allow(unsafe_code)]

mod hooks;
mod runtime;

use windows_sys::Win32::Foundation::E_FAIL;

polymer_hook::export_hook_entrypoints! {
    PolymerInstallXinputHook => match crate::hooks::HookInstallation::install() {
        Ok(_) => {
            tracing::debug!("installed XInput virtual gamepad hooks");
            0
        }
        Err(_) => {
            tracing::debug!("failed to enable XInput detours");
            E_FAIL
        }
    };
    PolymerUninstallXinputHook =>
        crate::hooks::HookInstallation::uninstall().map_or(E_FAIL, |()| 0);
}
