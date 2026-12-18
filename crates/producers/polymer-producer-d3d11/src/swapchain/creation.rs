use super::{CreateInfo, D3d11VirtualBackend};
use polymer_hook_dxgi::swapchain::DxgiSwapchainFactory;
use windows::{
    Win32::Graphics::{Direct3D11::*, Dxgi::*},
    core::{IUnknown, Interface},
};

pub struct D3d11Creation {
    device: ID3D11Device,
}

impl DxgiSwapchainFactory for D3d11Creation {
    type Backend = D3d11VirtualBackend;

    fn open(device_or_queue: &IUnknown) -> windows::core::Result<Option<Self>> {
        let Ok(device) = device_or_queue.cast::<ID3D11Device>() else {
            return Ok(None);
        };
        Ok(Some(Self { device }))
    }

    fn device(&self) -> windows::core::Result<IUnknown> {
        self.device.cast()
    }

    fn create_info(&self, description: &DXGI_SWAP_CHAIN_DESC1) -> CreateInfo {
        CreateInfo {
            device: self.device.clone(),
            format: description.Format,
            image_count: description.BufferCount,
            bind: if description
                .BufferUsage
                .contains(DXGI_USAGE_UNORDERED_ACCESS)
            {
                D3D11_BIND_UNORDERED_ACCESS
            } else {
                D3D11_BIND_FLAG(0)
            },
        }
    }
}
