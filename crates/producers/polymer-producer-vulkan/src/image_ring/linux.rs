use super::ExportImageRingDesc;
use crate::ExternalDevice;
use ash::vk;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

/// Exports dedicated allocations as opaque file descriptors, laid out as
/// `ExternalImageKind::OpaqueFd` describes so the consumer can import them.
pub(super) struct Exporter;

pub(super) struct SharedImage(OwnedFd);

impl SharedImage {
    pub(super) fn raw_handle(&self) -> i64 {
        i64::from(self.0.as_raw_fd())
    }
}

impl Exporter {
    pub(super) const KIND: polymer_protocol::ExternalImageKind =
        polymer_protocol::ExternalImageKind::OpaqueFd;
    pub(super) const HANDLE_TYPE: vk::ExternalMemoryHandleTypeFlags =
        vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD;

    pub(super) fn new(_external: &ExternalDevice) -> Result<Self, vk::Result> {
        Ok(Self)
    }

    pub(super) fn describe(
        desc: &ExportImageRingDesc,
    ) -> (vk::ImageCreateFlags, vk::Format, vk::ImageUsageFlags) {
        let format = match desc.format {
            vk::Format::B8G8R8A8_SRGB => vk::Format::B8G8R8A8_UNORM,
            vk::Format::R8G8B8A8_SRGB => vk::Format::R8G8B8A8_UNORM,
            format => format,
        };
        (
            vk::ImageCreateFlags::MUTABLE_FORMAT,
            format,
            desc.usage
                | vk::ImageUsageFlags::COLOR_ATTACHMENT
                | vk::ImageUsageFlags::SAMPLED
                | vk::ImageUsageFlags::TRANSFER_SRC
                | vk::ImageUsageFlags::TRANSFER_DST,
        )
    }

    pub(super) fn allocate(
        &self,
        external: &ExternalDevice,
        image: vk::Image,
        _desc: &ExportImageRingDesc,
    ) -> Result<(vk::DeviceMemory, SharedImage), vk::Result> {
        let device = &external.device;
        let requirements = unsafe { device.get_image_memory_requirements(image) };
        let mut export = vk::ExportMemoryAllocateInfo::default().handle_types(Self::HANDLE_TYPE);
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
        let info = vk::MemoryAllocateInfo::default()
            .push_next(&mut export)
            .push_next(&mut dedicated)
            .allocation_size(requirements.size)
            .memory_type_index(external.device_local_type(requirements.memory_type_bits)?);
        let memory = unsafe { device.allocate_memory(&info, None)? };
        let request = vk::MemoryGetFdInfoKHR::default()
            .memory(memory)
            .handle_type(Self::HANDLE_TYPE);
        let mut descriptor = -1;
        let result =
            unsafe { (external.get_memory_fd)(device.handle(), &request, &mut descriptor) };
        if result != vk::Result::SUCCESS {
            unsafe { device.free_memory(memory, None) };
            return Err(result);
        }
        Ok((
            memory,
            SharedImage(unsafe { OwnedFd::from_raw_fd(descriptor) }),
        ))
    }
}
