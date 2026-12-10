use crate::Extent2D;
use polymer_protocol::AdapterLuid;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::{
    Win32::{
        Foundation::{E_POINTER, GENERIC_ALL, LUID},
        Graphics::{
            Direct3D::D3D_FEATURE_LEVEL_11_0,
            Direct3D12::*,
            Dxgi::{
                Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC},
                CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter1, IDXGIFactory4,
            },
        },
    },
    core::Error,
};

/// The step of shared D3D12 object creation that failed.
#[derive(Debug)]
pub enum SharedD3d12Error {
    Create(Error),
    Missing,
    Share(Error),
}

impl From<SharedD3d12Error> for Error {
    fn from(error: SharedD3d12Error) -> Self {
        match error {
            SharedD3d12Error::Create(error) | SharedD3d12Error::Share(error) => error,
            SharedD3d12Error::Missing => Error::from_hresult(E_POINTER),
        }
    }
}

/// A D3D12 device on the adapter that owns an exported image ring.
pub struct D3d12Adapter;

impl D3d12Adapter {
    pub fn device(luid: AdapterLuid) -> windows::core::Result<ID3D12Device> {
        unsafe {
            let factory = CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let adapter = factory.EnumAdapterByLuid::<IDXGIAdapter1>(LUID {
                LowPart: luid.low_part,
                HighPart: luid.high_part,
            })?;
            let mut device = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device)?;
            device.ok_or_else(|| Error::from_hresult(E_POINTER))
        }
    }

    fn share(
        device: &ID3D12Device,
        object: impl windows::core::Param<ID3D12DeviceChild>,
    ) -> Result<OwnedHandle, SharedD3d12Error> {
        let handle = unsafe { device.CreateSharedHandle(object, None, GENERIC_ALL.0, None) }
            .map_err(SharedD3d12Error::Share)?;
        Ok(unsafe { OwnedHandle::from_raw_handle(handle.0) })
    }
}

/// A committed texture exported through an NT handle.
pub struct SharedD3d12Image {
    pub resource: ID3D12Resource,
    pub handle: OwnedHandle,
}

impl SharedD3d12Image {
    pub fn new(
        device: &ID3D12Device,
        extent: Extent2D,
        format: DXGI_FORMAT,
        flags: D3D12_RESOURCE_FLAGS,
    ) -> Result<Self, SharedD3d12Error> {
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_UNKNOWN,
            MemoryPoolPreference: D3D12_MEMORY_POOL_UNKNOWN,
            CreationNodeMask: 1,
            VisibleNodeMask: 1,
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(extent.width),
            Height: extent.height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: flags,
            ..Default::default()
        };
        let mut resource: Option<ID3D12Resource> = None;
        unsafe {
            device.CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_SHARED,
                &desc,
                D3D12_RESOURCE_STATE_COMMON,
                None,
                &mut resource,
            )
        }
        .map_err(SharedD3d12Error::Create)?;
        let resource = resource.ok_or(SharedD3d12Error::Missing)?;
        let handle = D3d12Adapter::share(device, &resource)?;
        Ok(Self { resource, handle })
    }

    pub fn raw_handle(&self) -> isize {
        self.handle.as_raw_handle() as isize
    }
}

/// A fence exported through an NT handle.
pub struct SharedD3d12Fence {
    pub fence: ID3D12Fence,
    pub handle: OwnedHandle,
}

impl SharedD3d12Fence {
    pub fn new(device: &ID3D12Device) -> Result<Self, SharedD3d12Error> {
        let fence = unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_SHARED) }
            .map_err(SharedD3d12Error::Create)?;
        let handle = D3d12Adapter::share(device, &fence)?;
        Ok(Self { fence, handle })
    }

    pub fn raw_handle(&self) -> isize {
        self.handle.as_raw_handle() as isize
    }
}
