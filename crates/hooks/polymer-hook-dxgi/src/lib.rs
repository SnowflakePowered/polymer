//! DXGI swapchain interception shared by D3D11 and D3D12.
#![cfg(windows)]
#![allow(unsafe_code)]

mod hooks;
mod install;
mod runtime;
mod vtable;

pub use runtime::{install_factory, install_factory_interface, install_factory_interfaces};

use windows_sys::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG},
        System::LibraryLoader::GetModuleHandleW,
    },
    w,
};

unsafe fn dxgi_hook_export<T: Copy>(name: &std::ffi::CStr) -> Option<T> {
    let module = unsafe { GetModuleHandleW(w!("polymer_hook_dxgi.dll")) };
    if module.is_null() {
        return None;
    }
    unsafe { polymer_hook::module::symbol(module, name) }
}

polymer_hook::export_hook_entrypoints! {
    #[log_file = polymer_hook::config::DXGI_LOG_FILE]
    PolymerInstallDxgiHook => {
        if let Err(error) = polymer_hook::config::require_swapchain() {
            tracing::error!(%error, "DXGI presentation configuration rejected");
            return E_INVALIDARG;
        }
        // These detours only see factories created after they are installed, so
        // record whether DXGI was already running when this process was hooked.
        // A process injected after it built its factory reports a loaded module
        // here and then never logs a created factory, which is the signature of
        // arriving too late rather than of the detours failing.
        let already_loaded = !unsafe { GetModuleHandleW(w!("dxgi.dll")) }.is_null();
        tracing::debug!(
            "install requested in process {} (dxgi already loaded: {already_loaded})",
            std::process::id()
        );
        if crate::hooks::HookInstallation::install().is_ok() {
            tracing::debug!("factory creation detours installed");
            0
        } else {
            tracing::debug!("factory creation detours failed to install");
            E_FAIL
        }
    };
    PolymerUninstallDxgiHook =>
        crate::hooks::HookInstallation::uninstall().map_or(E_FAIL, |()| 0);
}

pub mod swapchain;
pub use swapchain::{SwapchainCreateInfo, VirtualSwapchainClaim};

pub fn register_virtual_claim(claim: VirtualSwapchainClaim) {
    type Register = unsafe extern "system" fn(VirtualSwapchainClaim);
    if let Some(register) =
        unsafe { dxgi_hook_export::<Register>(c"PolymerRegisterVirtualDxgiClaim") }
    {
        unsafe {
            register(claim);
        }
    } else {
        swapchain::CreationDispatch::register(claim);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn PolymerRegisterVirtualDxgiClaim(claim: VirtualSwapchainClaim) {
    swapchain::CreationDispatch::register(claim);
}
