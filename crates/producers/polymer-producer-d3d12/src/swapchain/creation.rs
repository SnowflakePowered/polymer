use super::{CreateInfo, D3d12VirtualBackend, frontend::D3d12Frontend};
use polymer_hook_dxgi::swapchain::{DxgiSwapchainFactory, VirtualDxgiDriver};
use polymer_platform_windows::FixedWindowBinding;
use polymer_presentation::swapchain::{SourceRegistration, SwapchainController};
use std::sync::Arc;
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
    const API: &'static str = "D3D12";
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
        }
    }

    fn driver(
        self,
        controller: SwapchainController<D3d12VirtualBackend>,
        registration: SourceRegistration,
        fixed: FixedWindowBinding,
    ) -> windows::core::Result<Arc<dyn VirtualDxgiDriver>> {
        Ok(Arc::new(
            D3d12Frontend::new(controller)?.bind(registration, fixed),
        ))
    }
}
