use ash::vk;
use polymer_ipc::{StreamReady, Win32Resources};
use polymer_protocol::{AdapterLuid, ExternalImageKind, GraphicsHook};
use std::os::windows::io::AsRawHandle;

pub(crate) type SharedResources = Win32Resources;

pub(crate) fn physical_device_matches(
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
    stream: &StreamReady,
) -> bool {
    requested_adapter(stream)
        .is_none_or(|luid| physical_device_matches_luid(instance, physical_device, luid))
}

fn requested_adapter(stream: &StreamReady) -> Option<AdapterLuid> {
    (stream.adapter_luid.low_part != 0 || stream.adapter_luid.high_part != 0)
        .then_some(stream.adapter_luid)
}

pub fn physical_device_matches_luid(
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
    luid: AdapterLuid,
) -> bool {
    let mut id = vk::PhysicalDeviceIDProperties::default();
    let mut properties = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
    unsafe { instance.get_physical_device_properties2(physical_device, &mut properties) };
    let expected = [luid.low_part.to_le_bytes(), luid.high_part.to_le_bytes()].concat();
    id.device_luid_valid == vk::TRUE && id.device_luid[..8] == expected
}

#[allow(clippy::type_complexity)]
pub(crate) unsafe fn import_resources(
    instance: &ash::Instance,
    device: &ash::Device,
    physical_device: vk::PhysicalDevice,
    stream: &StreamReady,
    shared: &Win32Resources,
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
    let memory_handle_type = match stream.image_kind {
        ExternalImageKind::D3d11Resource => vk::ExternalMemoryHandleTypeFlags::D3D11_TEXTURE,
        ExternalImageKind::D3d12Resource => vk::ExternalMemoryHandleTypeFlags::D3D12_RESOURCE,
        ExternalImageKind::IOSurface
        | ExternalImageKind::DmaBuf
        | ExternalImageKind::ImageReader => {
            return Err(vk::Result::ERROR_FORMAT_NOT_SUPPORTED);
        }
    };
    let semaphore_handle_type = vk::ExternalSemaphoreHandleTypeFlags::D3D12_FENCE;
    let memory_properties =
        unsafe { instance.get_physical_device_memory_properties(physical_device) };
    let mut images = Vec::new();
    let mut memories = Vec::new();
    for handle in &shared.images {
        let raw_handle = handle.as_raw_handle() as isize;
        let mut external =
            vk::ExternalMemoryImageCreateInfo::default().handle_types(memory_handle_type);
        let mut usage = vk::ImageUsageFlags::TRANSFER_SRC | vk::ImageUsageFlags::SAMPLED;
        if stream.hook == GraphicsHook::OpenGl {
            usage |= vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_DST;
        }
        let image_info = vk::ImageCreateInfo::default()
            .push_next(&mut external)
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
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        let image = unsafe { device.create_image(&image_info, None)? };
        let requirements = unsafe { device.get_image_memory_requirements(image) };
        let mut compatible_bits = requirements.memory_type_bits;
        if memory_handle_type != vk::ExternalMemoryHandleTypeFlags::OPAQUE_WIN32 {
            let importer = ash::khr::external_memory_win32::Device::new(instance, device);
            let mut handle_properties = vk::MemoryWin32HandlePropertiesKHR::default();
            unsafe {
                importer.get_memory_win32_handle_properties(
                    memory_handle_type,
                    raw_handle,
                    &mut handle_properties,
                )?;
            }
            compatible_bits &= handle_properties.memory_type_bits;
        }
        let memory_type_index = memory_properties.memory_types
            [..memory_properties.memory_type_count as usize]
            .iter()
            .enumerate()
            .find(|(index, _)| compatible_bits & (1 << index) != 0)
            .map(|(index, _)| index as u32)
            .ok_or(vk::Result::ERROR_FEATURE_NOT_PRESENT)?;
        let mut import = vk::ImportMemoryWin32HandleInfoKHR::default()
            .handle_type(memory_handle_type)
            .handle(raw_handle);
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
        let allocation = vk::MemoryAllocateInfo::default()
            .push_next(&mut import)
            .push_next(&mut dedicated)
            .allocation_size(requirements.size)
            .memory_type_index(memory_type_index);
        let memory = unsafe { device.allocate_memory(&allocation, None)? };
        unsafe { device.bind_image_memory(image, memory, 0)? };
        images.push(image);
        memories.push(memory);
    }
    let importer = ash::khr::external_semaphore_win32::Device::new(instance, device);
    let consumer_timeline = Some(ConsumerTimeline(unsafe {
        import_timeline(
            device,
            &importer,
            semaphore_handle_type,
            shared.released.as_raw_handle() as isize,
        )?
    }));
    Ok((images, memories, consumer_timeline))
}

/// The consumer's release timeline: the producer's shared fence, imported.
pub(crate) struct ConsumerTimeline(pub(crate) vk::Semaphore);

impl ConsumerTimeline {
    pub(crate) fn value(&self, device: &ash::Device) -> Result<u64, vk::Result> {
        unsafe { device.get_semaphore_counter_value(self.0) }
    }

    pub(crate) fn signal(&self, device: &ash::Device, value: u64) -> Result<(), vk::Result> {
        unsafe {
            device.signal_semaphore(
                &vk::SemaphoreSignalInfo::default()
                    .semaphore(self.0)
                    .value(value),
            )
        }
    }

    pub(crate) fn destroy(&self, device: &ash::Device) {
        unsafe { device.destroy_semaphore(self.0, None) };
    }
}

unsafe fn import_timeline(
    device: &ash::Device,
    importer: &ash::khr::external_semaphore_win32::Device,
    handle_type: vk::ExternalSemaphoreHandleTypeFlags,
    handle: isize,
) -> Result<vk::Semaphore, vk::Result> {
    let mut timeline_type =
        vk::SemaphoreTypeCreateInfo::default().semaphore_type(vk::SemaphoreType::TIMELINE);
    let semaphore = unsafe {
        device.create_semaphore(
            &vk::SemaphoreCreateInfo::default().push_next(&mut timeline_type),
            None,
        )?
    };
    let import = vk::ImportSemaphoreWin32HandleInfoKHR::default()
        .semaphore(semaphore)
        .handle_type(handle_type)
        .handle(handle);
    if let Err(error) = unsafe { importer.import_semaphore_win32_handle(&import) } {
        unsafe { device.destroy_semaphore(semaphore, None) };
        return Err(error);
    }
    Ok(semaphore)
}
