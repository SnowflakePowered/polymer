//! Dolphin native-Windows Wii Remote enumeration and named-pipe redirection.
#![cfg(windows)]
#![allow(unsafe_code)]

mod configuration;
mod enumeration;
mod handles;
mod hooks;
mod runtime;

use windows_sys::Win32::Foundation::E_FAIL;

polymer_hook::export_hook_entrypoints! {
    PolymerInstallBluetoothApiWin32Hook =>
        crate::hooks::HookInstallation::install().map_or(E_FAIL, |_| 0);
    PolymerUninstallBluetoothApiWin32Hook =>
        crate::hooks::HookInstallation::uninstall().map_or(E_FAIL, |()| 0);
}
