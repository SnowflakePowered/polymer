//! D3D11 export detours and COM device bootstrap.
#![cfg(windows)]
#![allow(unsafe_code)]

mod ddi;
mod hooks;
mod install;
mod virtual_creation;

use windows_sys::Win32::Foundation::E_FAIL;

polymer_hook::export_hook_entrypoints! {
    #[log_file = polymer_hook::config::D3D11_LOG_FILE]
    PolymerInstallD3d11Hook => {
        if let Err(error) = polymer_hook::config::require_swapchain() {
            tracing::error!(%error, "D3D11 presentation configuration rejected");
            return windows_sys::Win32::Foundation::E_INVALIDARG;
        }
        polymer_hook_dxgi::register_virtual_claim(
            <polymer_producer_d3d11::swapchain::creation::D3d11Creation as polymer_hook_dxgi::swapchain::DxgiSwapchainFactory>::claim,
        );
        if let Err(error) = crate::ddi::Rotation::install() {
            tracing::error!(%error, "D3D11 driver rotation installation failed");
            return error.code().0;
        }
        crate::hooks::HookInstallation::install().map_or(E_FAIL, |()| 0)
    };
    PolymerUninstallD3d11Hook =>
        crate::hooks::HookInstallation::uninstall().map_or(E_FAIL, |()| 0);
}
