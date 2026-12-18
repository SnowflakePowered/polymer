use crate::ExternalDevice;
use ash::vk;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

/// The timeline's payload exported as an opaque file descriptor.
pub(super) struct SharedTimeline(OwnedFd);

impl SharedTimeline {
    const HANDLE_TYPE: vk::ExternalSemaphoreHandleTypeFlags =
        vk::ExternalSemaphoreHandleTypeFlags::OPAQUE_FD;

    pub(super) fn export_info() -> vk::ExportSemaphoreCreateInfo<'static> {
        vk::ExportSemaphoreCreateInfo::default().handle_types(Self::HANDLE_TYPE)
    }

    pub(super) fn share(
        external: &ExternalDevice,
        semaphore: vk::Semaphore,
    ) -> Result<Self, vk::Result> {
        let request = vk::SemaphoreGetFdInfoKHR::default()
            .semaphore(semaphore)
            .handle_type(Self::HANDLE_TYPE);
        let mut descriptor = -1;
        let result = unsafe {
            (external.get_semaphore_fd)(external.device.handle(), &request, &mut descriptor)
        };
        if result != vk::Result::SUCCESS {
            return Err(result);
        }
        Ok(Self(unsafe { OwnedFd::from_raw_fd(descriptor) }))
    }

    pub(super) fn raw_handle(&self) -> i64 {
        i64::from(self.0.as_raw_fd())
    }
}
