#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use self::linux::{Exporter, SharedImage};
#[cfg(windows)]
use self::windows::{Exporter, SharedImage};
use crate::ExternalDevice;
use ash::vk;

pub struct ExportImageRingDesc {
    pub extent: vk::Extent2D,
    pub format: vk::Format,
    pub slots: u32,
    pub usage: vk::ImageUsageFlags,
    pub queue_families: Vec<u32>,
    /// Linear tiling, for consumers that import by tiling rather than by
    /// modifier, such as OpenGL memory objects.
    pub linear: bool,
}

/// Native Vulkan images bound to the allocations shared with the consumer.
pub struct ExportImageRing {
    device: ash::Device,
    slots: Vec<ExportImageSlot>,
    layout: polymer_protocol::DmaBufLayout,
}

pub struct ExportImageSlot {
    image: vk::Image,
    memory: vk::DeviceMemory,
    shared: SharedImage,
}

impl ExportImageRing {
    pub const KIND: polymer_protocol::ExternalImageKind = Exporter::KIND;

    pub fn create(
        external: &ExternalDevice,
        desc: ExportImageRingDesc,
    ) -> Result<Self, vk::Result> {
        if desc.slots == 0 || desc.extent.width == 0 || desc.extent.height == 0 {
            return Err(vk::Result::ERROR_INITIALIZATION_FAILED);
        }
        let exporter = Exporter::new(external, &desc)?;
        let mut ring = Self {
            device: external.device.clone(),
            slots: Vec::with_capacity(desc.slots as usize),
            layout: polymer_protocol::DmaBufLayout::default(),
        };
        for _ in 0..desc.slots {
            ring.slots
                .push(ExportImageSlot::create(external, &exporter, &desc)?);
        }
        let (modifier, offset, stride) = ring.slots[0].shared.layout;
        if ring
            .slots
            .iter()
            .any(|slot| slot.shared.layout != ring.slots[0].shared.layout)
        {
            return Err(vk::Result::ERROR_FORMAT_NOT_SUPPORTED);
        }
        ring.layout = polymer_protocol::DmaBufLayout {
            device: external.device_uuid,
            modifier,
            offset,
            stride,
        };
        Ok(ring)
    }

    pub fn slots(&self) -> &[ExportImageSlot] {
        &self.slots
    }

    /// How every slot's memory is laid out.
    pub fn layout(&self) -> polymer_protocol::DmaBufLayout {
        self.layout
    }
}

impl Drop for ExportImageRing {
    fn drop(&mut self) {
        for slot in self.slots.drain(..) {
            unsafe {
                self.device.destroy_image(slot.image, None);
                self.device.free_memory(slot.memory, None);
            }
        }
    }
}

impl ExportImageSlot {
    pub fn image(&self) -> vk::Image {
        self.image
    }
    pub fn raw_handle(&self) -> i64 {
        self.shared.raw_handle()
    }

    /// The slot's memory as an opaque descriptor, for linear rings.
    #[cfg(target_os = "linux")]
    pub fn opaque_handle(&self) -> Option<std::os::fd::RawFd> {
        self.shared.opaque_handle()
    }

    fn create(
        external: &ExternalDevice,
        exporter: &Exporter,
        desc: &ExportImageRingDesc,
    ) -> Result<Self, vk::Result> {
        let device = &external.device;
        let (flags, format, usage) = Exporter::describe(desc);
        let info = vk::ImageCreateInfo::default()
            .flags(flags)
            .image_type(vk::ImageType::TYPE_2D)
            .format(format)
            .extent(vk::Extent3D {
                width: desc.extent.width,
                height: desc.extent.height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .usage(usage)
            .sharing_mode(if desc.queue_families.len() > 1 {
                vk::SharingMode::CONCURRENT
            } else {
                vk::SharingMode::EXCLUSIVE
            })
            .queue_family_indices(&desc.queue_families)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        let image = exporter.create_image(external, info)?;
        let (memory, shared) = match exporter.allocate(external, image, desc) {
            Ok(allocated) => allocated,
            Err(error) => {
                unsafe { device.destroy_image(image, None) };
                return Err(error);
            }
        };
        if let Err(error) = unsafe { device.bind_image_memory(image, memory, 0) } {
            unsafe {
                device.destroy_image(image, None);
                device.free_memory(memory, None);
            }
            return Err(error);
        }
        Ok(Self {
            image,
            memory,
            shared,
        })
    }
}
