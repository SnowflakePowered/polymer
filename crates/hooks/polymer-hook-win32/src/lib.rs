//! Early-process Win32 pointer and cursor interception.
#![cfg(windows)]
#![allow(unsafe_code)]

mod hooks;
mod runtime;

use windows_sys::Win32::Foundation::E_FAIL;

polymer_hook::export_hook_entrypoints! {
    PolymerInstallWin32Hook => match crate::hooks::HookInstallation::install() {
        Ok(runtime) => {
            runtime.start_input_receiver();
            0
        }
        Err(_) => E_FAIL,
    };
    PolymerUninstallWin32Hook =>
        crate::hooks::HookInstallation::uninstall().map_or(E_FAIL, |()| 0);
}
