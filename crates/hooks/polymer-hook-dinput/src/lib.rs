//! Early-process DirectInput detour and COM device interception.
#![cfg(windows)]
#![allow(unsafe_code)]

mod hooks;
mod runtime;
mod vtable;

use windows_sys::Win32::Foundation::E_FAIL;

polymer_hook::export_hook_entrypoints! {
    PolymerInstallDinputHook => match crate::hooks::HookInstallation::install() {
        Ok(runtime) => {
            runtime.start_input_receiver();
            0
        }
        Err(_) => E_FAIL,
    };
    PolymerUninstallDinputHook =>
        crate::hooks::HookInstallation::uninstall().map_or(E_FAIL, |()| 0);
}
