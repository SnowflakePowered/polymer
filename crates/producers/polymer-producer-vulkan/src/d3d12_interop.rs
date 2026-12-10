use ash::vk;
use polymer_presentation::{
    Extent2D,
    producer::d3d12::{D3d12Adapter, SharedD3d12Error, SharedD3d12Fence, SharedD3d12Image},
};
use polymer_protocol::AdapterLuid;
use windows::Win32::Graphics::{
    Direct3D12::{
        D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ID3D12Device,
    },
    Dxgi::Common::{
        DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM,
        DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT,
    },
};

pub(crate) fn create_device(luid: AdapterLuid) -> Result<ID3D12Device, vk::Result> {
    D3d12Adapter::device(luid).map_err(|_| vk::Result::ERROR_INITIALIZATION_FAILED)
}

pub(crate) fn create_resource(
    device: &ID3D12Device,
    extent: vk::Extent2D,
    format: vk::Format,
    usage: vk::ImageUsageFlags,
) -> Result<SharedD3d12Image, vk::Result> {
    let format = dxgi_format(format).ok_or(vk::Result::ERROR_FORMAT_NOT_SUPPORTED)?;
    let mut flags = D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS;
    if usage.contains(vk::ImageUsageFlags::COLOR_ATTACHMENT) {
        flags |= D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    }
    if usage.contains(vk::ImageUsageFlags::STORAGE) {
        flags |= D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    }
    let extent = Extent2D {
        width: extent.width,
        height: extent.height,
    };
    SharedD3d12Image::new(device, extent, format, flags).map_err(|error| match error {
        SharedD3d12Error::Create(_) => vk::Result::ERROR_OUT_OF_DEVICE_MEMORY,
        SharedD3d12Error::Missing => vk::Result::ERROR_INITIALIZATION_FAILED,
        SharedD3d12Error::Share(_) => vk::Result::ERROR_INVALID_EXTERNAL_HANDLE,
    })
}

pub(crate) fn create_fence(device: &ID3D12Device) -> Result<SharedD3d12Fence, vk::Result> {
    SharedD3d12Fence::new(device).map_err(|error| match error {
        SharedD3d12Error::Share(_) => vk::Result::ERROR_INVALID_EXTERNAL_HANDLE,
        _ => vk::Result::ERROR_INITIALIZATION_FAILED,
    })
}

pub(crate) fn dxgi_format(format: vk::Format) -> Option<DXGI_FORMAT> {
    Some(match format {
        vk::Format::R8G8B8A8_UNORM => DXGI_FORMAT_R8G8B8A8_UNORM,
        vk::Format::R8G8B8A8_SRGB => DXGI_FORMAT_R8G8B8A8_UNORM,
        vk::Format::B8G8R8A8_UNORM => DXGI_FORMAT_B8G8R8A8_UNORM,
        vk::Format::B8G8R8A8_SRGB => DXGI_FORMAT_B8G8R8A8_UNORM,
        vk::Format::A2B10G10R10_UNORM_PACK32 => DXGI_FORMAT_R10G10B10A2_UNORM,
        vk::Format::R16G16B16A16_SFLOAT => DXGI_FORMAT_R16G16B16A16_FLOAT,
        _ => return None,
    })
}
