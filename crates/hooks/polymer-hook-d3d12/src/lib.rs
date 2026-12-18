//! Register native D3D12 swapchain creation with the central DXGI hook.
#![cfg(windows)]
#![allow(unsafe_code)]

polymer_hook::export_hook_entrypoints! {
    #[log_file = polymer_hook::config::D3D12_LOG_FILE]
    PolymerInstallD3d12Hook => {
        if let Err(error) = polymer_hook::config::require_swapchain() {
            tracing::error!(%error, "D3D12 presentation configuration rejected");
            return windows::Win32::Foundation::E_INVALIDARG.0;
        }
        polymer_hook_dxgi::register_virtual_claim(
            <polymer_producer_d3d12::swapchain::creation::D3d12Creation as polymer_hook_dxgi::swapchain::DxgiSwapchainFactory>::claim,
        );
        0
    };
    PolymerUninstallD3d12Hook => 0;
}
