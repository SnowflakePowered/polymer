use super::ExportImageRingDesc;
use crate::ExternalDevice;
use ash::vk;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

/// Exports dedicated allocations as single-plane dma-bufs, so a consumer on
/// any driver version can import them by modifier.
pub(super) struct Exporter {
    formats: Vec<vk::Format>,
    modifiers: Vec<u64>,
    linear: bool,
}

pub(super) struct SharedImage {
    dma_buf: OwnedFd,
    opaque: Option<OwnedFd>,
    pub(super) layout: (u64, u32, u32),
}

impl SharedImage {
    pub(super) fn raw_handle(&self) -> i64 {
        i64::from(self.dma_buf.as_raw_fd())
    }

    pub(super) fn opaque_handle(&self) -> Option<RawFd> {
        self.opaque.as_ref().map(AsRawFd::as_raw_fd)
    }
}

impl Exporter {
    pub(super) const KIND: polymer_protocol::ExternalImageKind =
        polymer_protocol::ExternalImageKind::DmaBuf;
    const LINEAR: u64 = 0;

    pub(super) fn new(
        external: &ExternalDevice,
        desc: &ExportImageRingDesc,
    ) -> Result<Self, vk::Result> {
        let (flags, format, usage) = Self::describe(desc);
        let formats = match format {
            vk::Format::B8G8R8A8_UNORM => vec![format, vk::Format::B8G8R8A8_SRGB],
            vk::Format::R8G8B8A8_UNORM => vec![format, vk::Format::R8G8B8A8_SRGB],
            format => vec![format],
        };
        let mut exporter = Self {
            formats,
            modifiers: Vec::new(),
            linear: desc.linear,
        };
        if !desc.linear {
            exporter.modifiers = exporter.supported_modifiers(external, desc, flags, usage);
            if exporter.modifiers.is_empty() {
                return Err(vk::Result::ERROR_FORMAT_NOT_SUPPORTED);
            }
        }
        Ok(exporter)
    }

    fn handle_types(&self) -> vk::ExternalMemoryHandleTypeFlags {
        match self.linear {
            true => {
                vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT
                    | vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD
            }
            false => vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT,
        }
    }

    fn supported_modifiers(
        &self,
        external: &ExternalDevice,
        desc: &ExportImageRingDesc,
        flags: vk::ImageCreateFlags,
        usage: vk::ImageUsageFlags,
    ) -> Vec<u64> {
        let format = self.formats[0];
        let mut list = vk::DrmFormatModifierPropertiesListEXT::default();
        let mut properties = vk::FormatProperties2::default().push_next(&mut list);
        unsafe {
            (external.get_format_properties2)(external.physical_device, format, &mut properties)
        };
        let mut entries = vec![
            vk::DrmFormatModifierPropertiesEXT::default();
            list.drm_format_modifier_count as usize
        ];
        let mut list = vk::DrmFormatModifierPropertiesListEXT::default()
            .drm_format_modifier_properties(&mut entries);
        let mut properties = vk::FormatProperties2::default().push_next(&mut list);
        unsafe {
            (external.get_format_properties2)(external.physical_device, format, &mut properties)
        };
        entries
            .iter()
            .filter(|entry| entry.drm_format_modifier_plane_count == 1)
            .map(|entry| entry.drm_format_modifier)
            .filter(|&modifier| self.exportable(external, desc, flags, usage, modifier))
            .collect()
    }

    fn exportable(
        &self,
        external: &ExternalDevice,
        desc: &ExportImageRingDesc,
        flags: vk::ImageCreateFlags,
        usage: vk::ImageUsageFlags,
        modifier: u64,
    ) -> bool {
        let mut modifier_info = vk::PhysicalDeviceImageDrmFormatModifierInfoEXT::default()
            .drm_format_modifier(modifier)
            .sharing_mode(Self::sharing_mode(desc))
            .queue_family_indices(&desc.queue_families);
        let mut external_info = vk::PhysicalDeviceExternalImageFormatInfo::default()
            .handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
        let mut formats = vk::ImageFormatListCreateInfo::default().view_formats(&self.formats);
        let info = vk::PhysicalDeviceImageFormatInfo2::default()
            .push_next(&mut modifier_info)
            .push_next(&mut external_info)
            .push_next(&mut formats)
            .format(self.formats[0])
            .ty(vk::ImageType::TYPE_2D)
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(usage)
            .flags(flags);
        let mut external_properties = vk::ExternalImageFormatProperties::default();
        let mut properties =
            vk::ImageFormatProperties2::default().push_next(&mut external_properties);
        let result = unsafe {
            (external.get_image_format_properties2)(
                external.physical_device,
                &info,
                &mut properties,
            )
        };
        let extent = properties.image_format_properties.max_extent;
        result == vk::Result::SUCCESS
            && external_properties
                .external_memory_properties
                .external_memory_features
                .contains(vk::ExternalMemoryFeatureFlags::EXPORTABLE)
            && extent.width >= desc.extent.width
            && extent.height >= desc.extent.height
    }

    fn sharing_mode(desc: &ExportImageRingDesc) -> vk::SharingMode {
        match desc.queue_families.len() > 1 {
            true => vk::SharingMode::CONCURRENT,
            false => vk::SharingMode::EXCLUSIVE,
        }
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

    pub(super) fn create_image(
        &self,
        external: &ExternalDevice,
        info: vk::ImageCreateInfo<'_>,
    ) -> Result<vk::Image, vk::Result> {
        let mut external_image =
            vk::ExternalMemoryImageCreateInfo::default().handle_types(self.handle_types());
        let mut formats = vk::ImageFormatListCreateInfo::default().view_formats(&self.formats);
        let mut modifiers = vk::ImageDrmFormatModifierListCreateInfoEXT::default()
            .drm_format_modifiers(&self.modifiers);
        let info = info.push_next(&mut external_image).push_next(&mut formats);
        let info = match self.linear {
            true => info.tiling(vk::ImageTiling::LINEAR),
            false => info
                .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
                .push_next(&mut modifiers),
        };
        unsafe { external.device.create_image(&info, None) }
    }

    pub(super) fn allocate(
        &self,
        external: &ExternalDevice,
        image: vk::Image,
        _desc: &ExportImageRingDesc,
    ) -> Result<(vk::DeviceMemory, SharedImage), vk::Result> {
        let device = &external.device;
        let layout = self.layout(external, image)?;
        let requirements = unsafe { device.get_image_memory_requirements(image) };
        let mut export = vk::ExportMemoryAllocateInfo::default().handle_types(self.handle_types());
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
        let info = vk::MemoryAllocateInfo::default()
            .push_next(&mut export)
            .push_next(&mut dedicated)
            .allocation_size(requirements.size)
            .memory_type_index(external.device_local_type(requirements.memory_type_bits)?);
        let memory = unsafe { device.allocate_memory(&info, None)? };
        let exported = Self::export(
            external,
            memory,
            vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT,
        )
        .and_then(|dma_buf| {
            let opaque = self
                .linear
                .then(|| {
                    Self::export(
                        external,
                        memory,
                        vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD,
                    )
                })
                .transpose()?;
            Ok(SharedImage {
                dma_buf,
                opaque,
                layout,
            })
        });
        match exported {
            Ok(shared) => Ok((memory, shared)),
            Err(error) => {
                unsafe { device.free_memory(memory, None) };
                Err(error)
            }
        }
    }

    fn layout(
        &self,
        external: &ExternalDevice,
        image: vk::Image,
    ) -> Result<(u64, u32, u32), vk::Result> {
        let (modifier, aspect) = match self.linear {
            true => (Self::LINEAR, vk::ImageAspectFlags::COLOR),
            false => {
                let mut properties = vk::ImageDrmFormatModifierPropertiesEXT::default();
                let result = unsafe {
                    (external.get_image_modifier)(external.device.handle(), image, &mut properties)
                };
                if result != vk::Result::SUCCESS {
                    return Err(result);
                }
                (
                    properties.drm_format_modifier,
                    vk::ImageAspectFlags::MEMORY_PLANE_0_EXT,
                )
            }
        };
        let plane = unsafe {
            external.device.get_image_subresource_layout(
                image,
                vk::ImageSubresource::default().aspect_mask(aspect),
            )
        };
        let offset = u32::try_from(plane.offset).map_err(|_| vk::Result::ERROR_UNKNOWN)?;
        let stride = u32::try_from(plane.row_pitch).map_err(|_| vk::Result::ERROR_UNKNOWN)?;
        Ok((modifier, offset, stride))
    }

    fn export(
        external: &ExternalDevice,
        memory: vk::DeviceMemory,
        handle_type: vk::ExternalMemoryHandleTypeFlags,
    ) -> Result<OwnedFd, vk::Result> {
        let request = vk::MemoryGetFdInfoKHR::default()
            .memory(memory)
            .handle_type(handle_type);
        let mut descriptor = -1;
        let result = unsafe {
            (external.get_memory_fd)(external.device.handle(), &request, &mut descriptor)
        };
        match result {
            vk::Result::SUCCESS => Ok(unsafe { OwnedFd::from_raw_fd(descriptor) }),
            error => Err(error),
        }
    }
}
