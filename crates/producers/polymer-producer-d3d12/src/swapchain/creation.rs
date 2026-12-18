use super::{CreateInfo, D3d12VirtualBackend};
use polymer_hook_dxgi::swapchain::DxgiSwapchainFactory;
use windows::{
    Win32::{
        Foundation::E_POINTER,
        Graphics::{Direct3D12::*, Dxgi::*},
    },
    core::{Error, IUnknown, Interface},
};

pub struct D3d12Creation {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
}

impl DxgiSwapchainFactory for D3d12Creation {
    type Backend = D3d12VirtualBackend;

    fn open(device_or_queue: &IUnknown) -> windows::core::Result<Option<Self>> {
        let Ok(queue) = device_or_queue.cast::<ID3D12CommandQueue>() else {
            return Ok(None);
        };
        let mut device: Option<ID3D12Device> = None;
        unsafe {
            queue.GetDevice(&mut device)?;
        }
        let device = device.ok_or_else(|| Error::from_hresult(E_POINTER))?;
        Ok(Some(Self { device, queue }))
    }

    fn device(&self) -> windows::core::Result<IUnknown> {
        self.device.cast()
    }

    fn create_info(&self, description: &DXGI_SWAP_CHAIN_DESC1) -> CreateInfo {
        CreateInfo {
            device: self.device.clone(),
            queue: self.queue.clone(),
            format: description.Format,
            image_count: description.BufferCount,
            flags: if description
                .BufferUsage
                .contains(DXGI_USAGE_UNORDERED_ACCESS)
            {
                D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
            } else {
                D3D12_RESOURCE_FLAG_NONE
            },
        }
    }
}
