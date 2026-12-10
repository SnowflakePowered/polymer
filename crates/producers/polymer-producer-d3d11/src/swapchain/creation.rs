use super::{CreateInfo, D3d11VirtualBackend, frontend::D3d11Frontend};
use polymer_hook_dxgi::swapchain::{DxgiSwapchainFactory, VirtualDxgiDriver};
use polymer_platform_windows::FixedWindowBinding;
use polymer_presentation::swapchain::{SourceRegistration, SwapchainController};
use std::sync::Arc;
use windows::{
    Win32::Graphics::{Direct3D11::*, Dxgi::*},
    core::{IUnknown, Interface},
};

pub struct D3d11Creation {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
}

impl DxgiSwapchainFactory for D3d11Creation {
    const API: &'static str = "D3D11";
    type Backend = D3d11VirtualBackend;

    fn open(device_or_queue: &IUnknown) -> windows::core::Result<Option<Self>> {
        let Ok(device) = device_or_queue.cast::<ID3D11Device>() else {
            return Ok(None);
        };
        let context = unsafe { device.GetImmediateContext()? };
        Ok(Some(Self { device, context }))
    }

    fn device(&self) -> windows::core::Result<IUnknown> {
        self.device.cast()
    }

    fn create_info(&self, description: &DXGI_SWAP_CHAIN_DESC1) -> CreateInfo {
        CreateInfo {
            device: self.device.clone(),
            format: description.Format,
            image_count: description.BufferCount,
        }
    }

    fn driver(
        self,
        controller: SwapchainController<D3d11VirtualBackend>,
        registration: SourceRegistration,
        fixed: FixedWindowBinding,
    ) -> windows::core::Result<Arc<dyn VirtualDxgiDriver>> {
        let mut driver = D3d11Frontend::new(controller, self.context)?;
        Arc::get_mut(&mut driver)
            .expect("new frontend")
            .bind(registration, fixed)?;
        Ok(driver)
    }
}
