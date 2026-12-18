use ash::vk;
use polymer_ipc::{FdResources, StreamReady};
use polymer_protocol::{DeviceUuids, ExternalImageKind};
use std::{
    io,
    os::fd::{AsRawFd, IntoRawFd, OwnedFd},
    sync::atomic::{AtomicBool, Ordering},
};

pub(crate) type SharedResources = FdResources;

const MEMORY: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD;
const SEMAPHORE: vk::ExternalSemaphoreHandleTypeFlags =
    vk::ExternalSemaphoreHandleTypeFlags::OPAQUE_FD;

/// Whether `physical_device` can import `stream`: opaque handles only import
/// on the exporter's device and driver.
pub fn physical_device_matches(
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
    stream: &StreamReady,
) -> bool {
    let mut id = vk::PhysicalDeviceIDProperties::default();
    let mut properties = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
    unsafe { instance.get_physical_device_properties2(physical_device, &mut properties) };
    let uuids = DeviceUuids {
        device: id.device_uuid,
        driver: id.driver_uuid,
    };
    stream.image_kind == ExternalImageKind::OpaqueFd && uuids == stream.device_uuids
}

fn duplicate(descriptor: &OwnedFd) -> Result<OwnedFd, vk::Result> {
    descriptor
        .try_clone()
        .map_err(|_| vk::Result::ERROR_TOO_MANY_OBJECTS)
}

/// Imports a timeline semaphore, taking ownership of `descriptor` on success.
unsafe fn import_timeline(
    instance: &ash::Instance,
    device: &ash::Device,
    descriptor: OwnedFd,
) -> Result<vk::Semaphore, vk::Result> {
    let mut timeline =
        vk::SemaphoreTypeCreateInfo::default().semaphore_type(vk::SemaphoreType::TIMELINE);
    let semaphore = unsafe {
        device.create_semaphore(
            &vk::SemaphoreCreateInfo::default().push_next(&mut timeline),
            None,
        )?
    };
    let import = vk::ImportSemaphoreFdInfoKHR::default()
        .semaphore(semaphore)
        .handle_type(SEMAPHORE)
        .fd(descriptor.as_raw_fd());
    let importer = ash::khr::external_semaphore_fd::Device::new(instance, device);
    if let Err(error) = unsafe { importer.import_semaphore_fd(&import) } {
        unsafe { device.destroy_semaphore(semaphore, None) };
        return Err(error);
    }
    let _ = descriptor.into_raw_fd();
    Ok(semaphore)
}

/// Creates an image laid out as `ExternalImageKind::OpaqueFd` describes and
/// binds it to an import of `descriptor`.
unsafe fn import_image(
    device: &ash::Device,
    memory_properties: &vk::PhysicalDeviceMemoryProperties,
    stream: &StreamReady,
    format: vk::Format,
    descriptor: &OwnedFd,
) -> Result<(vk::Image, vk::DeviceMemory), vk::Result> {
    let mut external = vk::ExternalMemoryImageCreateInfo::default().handle_types(MEMORY);
    let info = vk::ImageCreateInfo::default()
        .push_next(&mut external)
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
        .tiling(vk::ImageTiling::OPTIMAL)
        .usage(
            vk::ImageUsageFlags::COLOR_ATTACHMENT
                | vk::ImageUsageFlags::SAMPLED
                | vk::ImageUsageFlags::TRANSFER_SRC
                | vk::ImageUsageFlags::TRANSFER_DST,
        )
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .initial_layout(vk::ImageLayout::UNDEFINED);
    let image = unsafe { device.create_image(&info, None)? };
    match unsafe { import_memory(device, memory_properties, image, descriptor) } {
        Ok(memory) => Ok((image, memory)),
        Err(error) => {
            unsafe { device.destroy_image(image, None) };
            Err(error)
        }
    }
}

unsafe fn import_memory(
    device: &ash::Device,
    memory_properties: &vk::PhysicalDeviceMemoryProperties,
    image: vk::Image,
    descriptor: &OwnedFd,
) -> Result<vk::DeviceMemory, vk::Result> {
    let requirements = unsafe { device.get_image_memory_requirements(image) };
    let memory_type = memory_properties.memory_types
        [..memory_properties.memory_type_count as usize]
        .iter()
        .enumerate()
        .find(|(index, ty)| {
            requirements.memory_type_bits & (1 << index) != 0
                && ty
                    .property_flags
                    .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
        })
        .map(|(index, _)| index as u32)
        .ok_or(vk::Result::ERROR_FEATURE_NOT_PRESENT)?;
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
) -> Result<(Vec<vk::Image>, Vec<vk::DeviceMemory>, Option<vk::Semaphore>), vk::Result> {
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
            let (image, memory) =
                unsafe { import_image(device, &memory_properties, stream, format, descriptor)? };
            images.push(image);
            memories.push(memory);
            Ok(())
        })
        .and_then(|()| unsafe { import_timeline(instance, device, duplicate(&shared.released)?) });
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

/// Waits on a producer's ready timeline through a device of its own.
pub struct ProducerTimeline {
    _entry: ash::Entry,
    instance: ash::Instance,
    device: ash::Device,
    semaphore: vk::Semaphore,
    closed: AtomicBool,
}

impl ProducerTimeline {
    /// `vkWaitSemaphores` cannot be interrupted, so waits run in slices that
    /// notice `close`.
    const WAIT_SLICE: u64 = 50_000_000;

    pub fn open(stream: &StreamReady, resources: &FdResources) -> io::Result<Self> {
        let entry = unsafe { ash::Entry::load() }.map_err(io::Error::other)?;
        let application = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_2);
        let instance = unsafe {
            entry.create_instance(
                &vk::InstanceCreateInfo::default().application_info(&application),
                None,
            )
        }
        .map_err(io::Error::other)?;
        let opened = Self::device(&instance, stream).and_then(|device| {
            let semaphore = duplicate(&resources.ready)
                .and_then(|ready| unsafe { import_timeline(&instance, &device, ready) });
            semaphore
                .map(|semaphore| (device.clone(), semaphore))
                .inspect_err(|_| unsafe { device.destroy_device(None) })
        });
        match opened {
            Ok((device, semaphore)) => Ok(Self {
                _entry: entry,
                instance,
                device,
                semaphore,
                closed: AtomicBool::new(false),
            }),
            Err(error) => {
                unsafe { instance.destroy_instance(None) };
                Err(io::Error::other(error))
            }
        }
    }

    fn device(instance: &ash::Instance, stream: &StreamReady) -> Result<ash::Device, vk::Result> {
        let physical_device = unsafe { instance.enumerate_physical_devices()? }
            .into_iter()
            .find(|&physical_device| physical_device_matches(instance, physical_device, stream))
            .ok_or(vk::Result::ERROR_INCOMPATIBLE_DRIVER)?;
        let priorities = [1.0];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(0)
            .queue_priorities(&priorities)];
        let extensions = [ash::khr::external_semaphore_fd::NAME.as_ptr()];
        let mut features = vk::PhysicalDeviceVulkan12Features::default().timeline_semaphore(true);
        let info = vk::DeviceCreateInfo::default()
            .push_next(&mut features)
            .queue_create_infos(&queues)
            .enabled_extension_names(&extensions);
        unsafe { instance.create_device(physical_device, &info, None) }
    }

    /// Blocks until the timeline passes `observed`, returning its new value,
    /// or `None` once closed or the device is lost.
    pub fn wait_beyond(&self, observed: u64) -> Option<u64> {
        let semaphores = [self.semaphore];
        let values = [observed.saturating_add(1)];
        let wait = vk::SemaphoreWaitInfo::default()
            .semaphores(&semaphores)
            .values(&values);
        while !self.closed.load(Ordering::Acquire) {
            let value = unsafe { self.device.get_semaphore_counter_value(self.semaphore) }.ok()?;
            if value > observed {
                return Some(value);
            }
            match unsafe { self.device.wait_semaphores(&wait, Self::WAIT_SLICE) } {
                Ok(()) | Err(vk::Result::TIMEOUT) => {}
                Err(_) => return None,
            }
        }
        None
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }
}

impl Drop for ProducerTimeline {
    fn drop(&mut self) {
        unsafe {
            self.device.destroy_semaphore(self.semaphore, None);
            self.device.destroy_device(None);
            self.instance.destroy_instance(None);
        }
    }
}
