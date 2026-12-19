//! A Vulkan device on the GL context's GPU and driver. GL cannot export
//! dma-bufs or signal timeline values, so this device allocates the shared
//! images and relays binary GL semaphores onto the stream's timelines.

use ash::vk;
use polymer_producer_vulkan::ExternalDevice;
use polymer_protocol::AdapterLuid;
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd};

pub(super) struct Bridge {
    pub external: ExternalDevice,
    queue: vk::Queue,
    import_semaphore_fd: vk::PFN_vkImportSemaphoreFdKHR,
    fence: vk::Semaphore,
    instance: ash::Instance,
    _entry: ash::Entry,
}

impl Bridge {
    const EXTENSIONS: [&std::ffi::CStr; 3] = [
        ash::khr::external_memory_fd::NAME,
        ash::ext::external_memory_dma_buf::NAME,
        ash::khr::external_semaphore_fd::NAME,
    ];

    pub fn open(uuids: ([u8; 16], [u8; 16])) -> Result<Self, String> {
        let entry = unsafe { ash::Entry::load() }.map_err(|error| error.to_string())?;
        let application = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_2);
        let instance = unsafe {
            entry.create_instance(
                &vk::InstanceCreateInfo::default().application_info(&application),
                None,
            )
        }
        .map_err(|error| format!("vkCreateInstance: {error}"))?;
        match unsafe { Self::device(&instance, uuids) } {
            Ok((external, queue, import_semaphore_fd)) => {
                let fence = unsafe {
                    external
                        .device
                        .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)
                };
                Ok(Self {
                    fence: fence.map_err(|error| error.to_string())?,
                    external,
                    queue,
                    import_semaphore_fd,
                    instance,
                    _entry: entry,
                })
            }
            Err(error) => {
                unsafe { instance.destroy_instance(None) };
                Err(error)
            }
        }
    }

    unsafe fn device(
        instance: &ash::Instance,
        uuids: ([u8; 16], [u8; 16]),
    ) -> Result<(ExternalDevice, vk::Queue, vk::PFN_vkImportSemaphoreFdKHR), String> {
        let physical = unsafe { instance.enumerate_physical_devices() }
            .map_err(|error| error.to_string())?
            .into_iter()
            .find(|&physical| {
                let mut id = vk::PhysicalDeviceIDProperties::default();
                let mut properties = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
                unsafe { instance.get_physical_device_properties2(physical, &mut properties) };
                (id.device_uuid, id.driver_uuid) == uuids
            })
            .ok_or("no Vulkan device matches the OpenGL context's GPU")?;
        let priorities = [1.0];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(0)
            .queue_priorities(&priorities)];
        let extensions = Self::EXTENSIONS.map(|name| name.as_ptr());
        let mut features = vk::PhysicalDeviceVulkan12Features::default().timeline_semaphore(true);
        let device = unsafe {
            instance.create_device(
                physical,
                &vk::DeviceCreateInfo::default()
                    .queue_create_infos(&queues)
                    .enabled_extension_names(&extensions)
                    .push_next(&mut features),
                None,
            )
        }
        .map_err(|error| format!("vkCreateDevice: {error}"))?;
        let memory_fd = ash::khr::external_memory_fd::Device::new(instance, &device);
        let semaphore_fd = ash::khr::external_semaphore_fd::Device::new(instance, &device);
        let modifier = ash::ext::image_drm_format_modifier::Device::new(instance, &device);
        let queue = unsafe { device.get_device_queue(0, 0) };
        Ok((
            ExternalDevice {
                physical_device: physical,
                get_format_properties2: instance.fp_v1_1().get_physical_device_format_properties2,
                get_image_format_properties2: instance
                    .fp_v1_1()
                    .get_physical_device_image_format_properties2,
                get_image_modifier: modifier.fp().get_image_drm_format_modifier_properties_ext,
                memory_properties: unsafe {
                    instance.get_physical_device_memory_properties(physical)
                },
                get_memory_fd: memory_fd.fp().get_memory_fd_khr,
                get_semaphore_fd: semaphore_fd.fp().get_semaphore_fd_khr,
                device,
                set_loader_data: None,
                supports_foreign_queue: false,
                adapter_luid: AdapterLuid {
                    low_part: 0,
                    high_part: 0,
                },
                device_uuid: uuids.0,
            },
            queue,
            semaphore_fd.fp().import_semaphore_fd_khr,
        ))
    }

    /// An exportable binary semaphore and the descriptor GL imports it from.
    pub fn binary(&self) -> Result<(vk::Semaphore, OwnedFd), vk::Result> {
        let device = &self.external.device;
        let mut export = vk::ExportSemaphoreCreateInfo::default()
            .handle_types(vk::ExternalSemaphoreHandleTypeFlags::OPAQUE_FD);
        let semaphore = unsafe {
            device.create_semaphore(
                &vk::SemaphoreCreateInfo::default().push_next(&mut export),
                None,
            )?
        };
        let request = vk::SemaphoreGetFdInfoKHR::default()
            .semaphore(semaphore)
            .handle_type(vk::ExternalSemaphoreHandleTypeFlags::OPAQUE_FD);
        let mut descriptor = -1;
        let result =
            unsafe { (self.external.get_semaphore_fd)(device.handle(), &request, &mut descriptor) };
        if result != vk::Result::SUCCESS {
            unsafe { device.destroy_semaphore(semaphore, None) };
            return Err(result);
        }
        Ok((semaphore, unsafe { OwnedFd::from_raw_fd(descriptor) }))
    }

    /// Relays a sync file onto `signal`.
    pub fn relay_fence(&self, fence: OwnedFd, signal: vk::Semaphore) -> Result<(), vk::Result> {
        let import = vk::ImportSemaphoreFdInfoKHR::default()
            .semaphore(self.fence)
            .flags(vk::SemaphoreImportFlags::TEMPORARY)
            .handle_type(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD)
            .fd(fence.as_raw_fd());
        let result = unsafe { (self.import_semaphore_fd)(self.external.device.handle(), &import) };
        if result != vk::Result::SUCCESS {
            return Err(result);
        }
        let _ = fence.into_raw_fd();
        self.relay((self.fence, 0), &[(signal, 0)])
    }

    /// Submits no work: only waits and signals, with timeline values for
    /// timeline semaphores and zero for binary ones.
    pub fn relay(
        &self,
        wait: (vk::Semaphore, u64),
        signal: &[(vk::Semaphore, u64)],
    ) -> Result<(), vk::Result> {
        let waits = [wait.0];
        let wait_values = [wait.1];
        let stages = [vk::PipelineStageFlags::ALL_COMMANDS];
        let (signals, signal_values): (Vec<_>, Vec<_>) = signal.iter().copied().unzip();
        let mut values = vk::TimelineSemaphoreSubmitInfo::default()
            .wait_semaphore_values(&wait_values)
            .signal_semaphore_values(&signal_values);
        unsafe {
            self.external.device.queue_submit(
                self.queue,
                &[vk::SubmitInfo::default()
                    .wait_semaphores(&waits)
                    .wait_dst_stage_mask(&stages)
                    .signal_semaphores(&signals)
                    .push_next(&mut values)],
                vk::Fence::null(),
            )
        }
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        unsafe {
            let _ = self.external.device.device_wait_idle();
            self.external.device.destroy_semaphore(self.fence, None);
            self.external.device.destroy_device(None);
            self.instance.destroy_instance(None);
        }
    }
}
