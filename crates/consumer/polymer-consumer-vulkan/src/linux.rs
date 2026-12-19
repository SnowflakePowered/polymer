use ash::vk;
use polymer_ipc::{FdResources, StreamReady};
use polymer_os_linux::Syncobj;
use polymer_protocol::ExternalImageKind;
use std::{
    io,
    os::fd::{AsFd, AsRawFd, FromRawFd, IntoRawFd, OwnedFd},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

pub(crate) type SharedResources = FdResources;

const MEMORY: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT;

/// Whether `physical_device` is the GPU that rendered `stream`.
pub fn physical_device_matches(
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
    stream: &StreamReady,
) -> bool {
    let mut id = vk::PhysicalDeviceIDProperties::default();
    let mut properties = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
    unsafe { instance.get_physical_device_properties2(physical_device, &mut properties) };
    stream.image_kind == ExternalImageKind::DmaBuf && id.device_uuid == stream.dma_buf.device
}

fn duplicate(descriptor: &OwnedFd) -> Result<OwnedFd, vk::Result> {
    descriptor
        .try_clone()
        .map_err(|_| vk::Result::ERROR_TOO_MANY_OBJECTS)
}

fn view_formats(format: vk::Format) -> Vec<vk::Format> {
    match format {
        vk::Format::B8G8R8A8_UNORM => vec![format, vk::Format::B8G8R8A8_SRGB],
        vk::Format::R8G8B8A8_UNORM => vec![format, vk::Format::R8G8B8A8_SRGB],
        format => vec![format],
    }
}

/// Creates an image laid out as the stream's `DmaBufLayout` describes and
/// binds it to an import of `descriptor`.
unsafe fn import_image(
    instance: &ash::Instance,
    device: &ash::Device,
    memory_properties: &vk::PhysicalDeviceMemoryProperties,
    stream: &StreamReady,
    format: vk::Format,
    descriptor: &OwnedFd,
) -> Result<(vk::Image, vk::DeviceMemory), vk::Result> {
    let planes = [vk::SubresourceLayout::default()
        .offset(u64::from(stream.dma_buf.offset))
        .row_pitch(u64::from(stream.dma_buf.stride))];
    let mut explicit = vk::ImageDrmFormatModifierExplicitCreateInfoEXT::default()
        .drm_format_modifier(stream.dma_buf.modifier)
        .plane_layouts(&planes);
    let mut external = vk::ExternalMemoryImageCreateInfo::default().handle_types(MEMORY);
    let formats = view_formats(format);
    let mut list = vk::ImageFormatListCreateInfo::default().view_formats(&formats);
    let info = vk::ImageCreateInfo::default()
        .push_next(&mut explicit)
        .push_next(&mut external)
        .push_next(&mut list)
        .flags(vk::ImageCreateFlags::MUTABLE_FORMAT)
        .image_type(vk::ImageType::TYPE_2D)
        .format(format)
        .extent(vk::Extent3D {
            width: stream.width,
            height: stream.height,
            depth: 1,
        })
        .mip_levels(1)
        .array_layers(1)
        .samples(vk::SampleCountFlags::TYPE_1)
        .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
        .usage(
            vk::ImageUsageFlags::COLOR_ATTACHMENT
                | vk::ImageUsageFlags::SAMPLED
                | vk::ImageUsageFlags::TRANSFER_SRC
                | vk::ImageUsageFlags::TRANSFER_DST,
        )
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .initial_layout(vk::ImageLayout::UNDEFINED);
    let image = unsafe { device.create_image(&info, None)? };
    match unsafe { import_memory(instance, device, memory_properties, image, descriptor) } {
        Ok(memory) => Ok((image, memory)),
        Err(error) => {
            unsafe { device.destroy_image(image, None) };
            Err(error)
        }
    }
}

unsafe fn import_memory(
    instance: &ash::Instance,
    device: &ash::Device,
    memory_properties: &vk::PhysicalDeviceMemoryProperties,
    image: vk::Image,
    descriptor: &OwnedFd,
) -> Result<vk::DeviceMemory, vk::Result> {
    let requirements = unsafe { device.get_image_memory_requirements(image) };
    let importer = ash::khr::external_memory_fd::Device::new(instance, device);
    let mut fd_properties = vk::MemoryFdPropertiesKHR::default();
    unsafe {
        importer.get_memory_fd_properties(MEMORY, descriptor.as_raw_fd(), &mut fd_properties)?
    };
    let allowed = requirements.memory_type_bits & fd_properties.memory_type_bits;
    let types = &memory_properties.memory_types[..memory_properties.memory_type_count as usize];
    let device_local = |ty: &vk::MemoryType| {
        ty.property_flags
            .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
    };
    let memory_type = (0..types.len())
        .filter(|index| allowed & (1 << index) != 0)
        .min_by_key(|&index| !device_local(&types[index]))
        .ok_or(vk::Result::ERROR_FEATURE_NOT_PRESENT)? as u32;
    let descriptor = duplicate(descriptor)?;
    let mut import = vk::ImportMemoryFdInfoKHR::default()
        .handle_type(MEMORY)
        .fd(descriptor.as_raw_fd());
    let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
    let allocation = vk::MemoryAllocateInfo::default()
        .push_next(&mut import)
        .push_next(&mut dedicated)
        .allocation_size(requirements.size)
        .memory_type_index(memory_type);
    let memory = unsafe { device.allocate_memory(&allocation, None)? };
    let _ = descriptor.into_raw_fd();
    if let Err(error) = unsafe { device.bind_image_memory(image, memory, 0) } {
        unsafe { device.free_memory(memory, None) };
        return Err(error);
    }
    Ok(memory)
}

#[allow(clippy::type_complexity)]
pub(crate) unsafe fn import_resources(
    instance: &ash::Instance,
    device: &ash::Device,
    physical_device: vk::PhysicalDevice,
    stream: &StreamReady,
    shared: &FdResources,
) -> Result<
    (
        Vec<vk::Image>,
        Vec<vk::DeviceMemory>,
        Option<ConsumerTimeline>,
    ),
    vk::Result,
> {
    let format =
        crate::format_for_stream(stream).map_err(|_| vk::Result::ERROR_FORMAT_NOT_SUPPORTED)?;
    let memory_properties =
        unsafe { instance.get_physical_device_memory_properties(physical_device) };
    let mut images = Vec::new();
    let mut memories = Vec::new();
    let imported = shared
        .images
        .iter()
        .try_for_each(|descriptor| {
            let (image, memory) = unsafe {
                import_image(
                    instance,
                    device,
                    &memory_properties,
                    stream,
                    format,
                    descriptor,
                )?
            };
            images.push(image);
            memories.push(memory);
            Ok(())
        })
        .and_then(|()| ConsumerTimeline::import(instance, device, &shared.released));
    match imported {
        Ok(released) => Ok((images, memories, Some(released))),
        Err(error) => {
            for (image, memory) in images.into_iter().zip(memories) {
                unsafe {
                    device.destroy_image(image, None);
                    device.free_memory(memory, None);
                }
            }
            Err(error)
        }
    }
}

/// The consumer's release timeline: the producer's syncobj, which each
/// release reaches through a binary semaphore's fence.
pub(crate) struct ConsumerTimeline {
    carrier: vk::Semaphore,
    exporter: ash::khr::external_semaphore_fd::Device,
    syncobj: Syncobj,
}

impl ConsumerTimeline {
    fn import(
        instance: &ash::Instance,
        device: &ash::Device,
        descriptor: &OwnedFd,
    ) -> Result<Self, vk::Result> {
        let syncobj = Syncobj::import(descriptor.as_fd())
            .map_err(|_| vk::Result::ERROR_INVALID_EXTERNAL_HANDLE)?;
        let mut export = vk::ExportSemaphoreCreateInfo::default()
            .handle_types(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD);
        let carrier = unsafe {
            device.create_semaphore(
                &vk::SemaphoreCreateInfo::default().push_next(&mut export),
                None,
            )?
        };
        Ok(Self {
            carrier,
            exporter: ash::khr::external_semaphore_fd::Device::new(instance, device),
            syncobj,
        })
    }

    pub(crate) fn carrier(&self) -> vk::Semaphore {
        self.carrier
    }

    /// Moves the fence of the submission that signalled the carrier onto
    /// `value`.
    pub(crate) fn publish(&self, _device: &ash::Device, value: u64) -> Result<(), vk::Result> {
        let descriptor = unsafe {
            self.exporter.get_semaphore_fd(
                &vk::SemaphoreGetFdInfoKHR::default()
                    .semaphore(self.carrier)
                    .handle_type(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD),
            )?
        };
        let published = match descriptor {
            -1 => self.syncobj.signal(value),
            descriptor => self
                .syncobj
                .attach(value, unsafe { OwnedFd::from_raw_fd(descriptor) }),
        };
        published.map_err(|_| vk::Result::ERROR_DEVICE_LOST)
    }

    pub(crate) fn value(&self, _device: &ash::Device) -> Result<u64, vk::Result> {
        self.syncobj
            .value()
            .map_err(|_| vk::Result::ERROR_DEVICE_LOST)
    }

    pub(crate) fn signal(&self, _device: &ash::Device, value: u64) -> Result<(), vk::Result> {
        self.syncobj
            .signal(value)
            .map_err(|_| vk::Result::ERROR_DEVICE_LOST)
    }

    pub(crate) fn destroy(&self, device: &ash::Device) {
        unsafe { device.destroy_semaphore(self.carrier, None) };
    }
}

/// Waits on a producer's ready timeline.
pub struct ProducerTimeline {
    syncobj: Syncobj,
    closed: AtomicBool,
}

impl ProducerTimeline {
    /// Waits cannot be interrupted, so they run in slices that notice `close`.
    const WAIT_SLICE: Duration = Duration::from_millis(50);

    pub fn open(stream: &StreamReady, resources: &FdResources) -> io::Result<Self> {
        if stream.image_kind != ExternalImageKind::DmaBuf {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "stream is not a dma-buf stream",
            ));
        }
        Ok(Self {
            syncobj: Syncobj::import(resources.ready.as_fd())?,
            closed: AtomicBool::new(false),
        })
    }

    /// Blocks until the timeline passes `observed`, returning its new value,
    /// or `None` once closed or the timeline fails.
    pub fn wait_beyond(&self, observed: u64) -> Option<u64> {
        while !self.closed.load(Ordering::Acquire) {
            let value = self.syncobj.value().ok()?;
            if value > observed {
                return Some(value);
            }
            self.syncobj
                .wait(observed.saturating_add(1), Self::WAIT_SLICE)
                .ok()?;
        }
        None
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }
}
