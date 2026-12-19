use super::ExportImageRingDesc;
use crate::ExternalDevice;
use ash::vk;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12Resource};

/// Imports D3D12 shared resources, which the consumer opens by NT handle.
pub(super) struct Exporter {
    d3d12: ID3D12Device,
}

pub(super) struct SharedImage {
    handle: OwnedHandle,
    _resource: ID3D12Resource,
    pub(super) layout: (u64, u32, u32),
}

impl SharedImage {
    pub(super) fn raw_handle(&self) -> i64 {
        self.handle.as_raw_handle() as i64
    }
}

impl Exporter {
    pub(super) const KIND: polymer_protocol::ExternalImageKind =
        polymer_protocol::ExternalImageKind::D3d12Resource;
    pub(super) const HANDLE_TYPE: vk::ExternalMemoryHandleTypeFlags =
        vk::ExternalMemoryHandleTypeFlags::D3D12_RESOURCE;

    pub(super) fn new(
        external: &ExternalDevice,
        _desc: &ExportImageRingDesc,
    ) -> Result<Self, vk::Result> {
        Ok(Self {
            d3d12: crate::d3d12_interop::create_device(external.adapter_luid)?,
        })
    }

    pub(super) fn describe(
        desc: &ExportImageRingDesc,
    ) -> (vk::ImageCreateFlags, vk::Format, vk::ImageUsageFlags) {
        (vk::ImageCreateFlags::empty(), desc.format, desc.usage)
    }

    pub(super) fn create_image(
        &self,
        external: &ExternalDevice,
        info: vk::ImageCreateInfo<'_>,
    ) -> Result<vk::Image, vk::Result> {
        let mut external_image =
            vk::ExternalMemoryImageCreateInfo::default().handle_types(Self::HANDLE_TYPE);
        let info = info
            .push_next(&mut external_image)
            .tiling(vk::ImageTiling::OPTIMAL);
        unsafe { external.device.create_image(&info, None) }
    }

    pub(super) fn allocate(
        &self,
        external: &ExternalDevice,
        image: vk::Image,
        desc: &ExportImageRingDesc,
    ) -> Result<(vk::DeviceMemory, SharedImage), vk::Result> {
        let shared = crate::d3d12_interop::create_resource(
            &self.d3d12,
            desc.extent,
            desc.format,
            desc.usage,
        )?;
        let device = &external.device;
        let requirements = unsafe { device.get_image_memory_requirements(image) };
        let mut properties = vk::MemoryWin32HandlePropertiesKHR::default();
        let result = unsafe {
            (external.get_memory_win32_handle_properties)(
                device.handle(),
                Self::HANDLE_TYPE,
                shared.handle.as_raw_handle() as _,
                &mut properties,
            )
        };
        if result != vk::Result::SUCCESS {
            return Err(result);
        }
        let memory_type = external
            .device_local_type(requirements.memory_type_bits & properties.memory_type_bits)?;
        let mut import = vk::ImportMemoryWin32HandleInfoKHR::default()
            .handle_type(Self::HANDLE_TYPE)
            .handle(shared.handle.as_raw_handle() as _);
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
        let info = vk::MemoryAllocateInfo::default()
            .push_next(&mut import)
            .push_next(&mut dedicated)
            .allocation_size(requirements.size)
            .memory_type_index(memory_type);
        let memory = unsafe { device.allocate_memory(&info, None)? };
        Ok((
            memory,
            SharedImage {
                handle: shared.handle,
                _resource: shared.resource,
                layout: (0, 0, 0),
            },
        ))
    }
}
