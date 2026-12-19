//! Native device dispatch and external-memory support.
use ash::vk;
use polymer_protocol::AdapterLuid;
use std::ffi::c_void;

pub type SetDeviceLoaderData = unsafe extern "system" fn(vk::Device, *mut c_void) -> vk::Result;

pub struct ExternalDevice {
    pub device: ash::Device,
    pub memory_properties: vk::PhysicalDeviceMemoryProperties,
    #[cfg(windows)]
    pub get_memory_win32_handle_properties: vk::PFN_vkGetMemoryWin32HandlePropertiesKHR,
    #[cfg(windows)]
    pub import_semaphore_win32_handle: vk::PFN_vkImportSemaphoreWin32HandleKHR,
    #[cfg(target_os = "linux")]
    pub get_memory_fd: vk::PFN_vkGetMemoryFdKHR,
    #[cfg(target_os = "linux")]
    pub get_semaphore_fd: vk::PFN_vkGetSemaphoreFdKHR,
    pub set_loader_data: Option<SetDeviceLoaderData>,
    pub supports_foreign_queue: bool,
    pub adapter_luid: AdapterLuid,
    pub device_uuid: [u8; 16],
    #[cfg(target_os = "linux")]
    pub physical_device: vk::PhysicalDevice,
    #[cfg(target_os = "linux")]
    pub get_format_properties2: vk::PFN_vkGetPhysicalDeviceFormatProperties2,
    #[cfg(target_os = "linux")]
    pub get_image_format_properties2: vk::PFN_vkGetPhysicalDeviceImageFormatProperties2,
    #[cfg(target_os = "linux")]
    pub get_image_modifier: vk::PFN_vkGetImageDrmFormatModifierPropertiesEXT,
}

impl ExternalDevice {
    /// The first device-local type `allowed` permits.
    pub(crate) fn device_local_type(&self, allowed: u32) -> Result<u32, vk::Result> {
        self.memory_properties.memory_types[..self.memory_properties.memory_type_count as usize]
            .iter()
            .enumerate()
            .find(|(index, ty)| {
                allowed & (1 << index) != 0
                    && ty
                        .property_flags
                        .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
            })
            .map(|(index, _)| index as u32)
            .ok_or(vk::Result::ERROR_FEATURE_NOT_PRESENT)
    }
}
