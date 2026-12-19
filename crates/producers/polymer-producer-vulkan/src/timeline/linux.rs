use crate::ExternalDevice;
use ash::vk;
use polymer_os_linux::Syncobj;
use std::{
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    time::Duration,
};

/// A DRM syncobj that mirrors the timeline for the consumer. Each publication
/// moves a binary semaphore's fence onto the syncobj, since timeline payloads
/// only import on the exporter's driver.
pub(super) struct SharedTimeline {
    device: ash::Device,
    get_semaphore_fd: vk::PFN_vkGetSemaphoreFdKHR,
    binary: vk::Semaphore,
    syncobj: Syncobj,
    exported: OwnedFd,
}

impl SharedTimeline {
    pub(super) fn share(
        external: &ExternalDevice,
        _semaphore: vk::Semaphore,
    ) -> Result<Self, vk::Result> {
        let syncobj = Syncobj::create().map_err(|_| vk::Result::ERROR_INITIALIZATION_FAILED)?;
        let exported = syncobj
            .export()
            .map_err(|_| vk::Result::ERROR_INITIALIZATION_FAILED)?;
        let mut export = vk::ExportSemaphoreCreateInfo::default()
            .handle_types(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD);
        let binary = unsafe {
            external.device.create_semaphore(
                &vk::SemaphoreCreateInfo::default().push_next(&mut export),
                None,
            )?
        };
        Ok(Self {
            device: external.device.clone(),
            get_semaphore_fd: external.get_semaphore_fd,
            binary,
            syncobj,
            exported,
        })
    }

    pub(super) fn raw_handle(&self) -> i64 {
        i64::from(self.exported.as_raw_fd())
    }

    pub(super) fn carrier(&self) -> Option<vk::Semaphore> {
        Some(self.binary)
    }

    pub(super) fn publish(&self, value: u64) -> Result<(), vk::Result> {
        let request = vk::SemaphoreGetFdInfoKHR::default()
            .semaphore(self.binary)
            .handle_type(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD);
        let mut descriptor = -1;
        let result =
            unsafe { (self.get_semaphore_fd)(self.device.handle(), &request, &mut descriptor) };
        if result != vk::Result::SUCCESS {
            return Err(result);
        }
        let published = match descriptor {
            -1 => self.syncobj.signal(value),
            descriptor => self
                .syncobj
                .attach(value, unsafe { OwnedFd::from_raw_fd(descriptor) }),
        };
        published.map_err(|_| vk::Result::ERROR_DEVICE_LOST)
    }

    pub(super) fn wait(
        &self,
        _semaphore: vk::Semaphore,
        value: u64,
        timeout: u64,
    ) -> Result<(), vk::Result> {
        match self.syncobj.wait(value, Duration::from_nanos(timeout)) {
            Ok(true) => Ok(()),
            Ok(false) => Err(vk::Result::TIMEOUT),
            Err(_) => Err(vk::Result::ERROR_DEVICE_LOST),
        }
    }

    pub(super) fn value(&self, _semaphore: vk::Semaphore) -> Result<u64, vk::Result> {
        self.syncobj
            .value()
            .map_err(|_| vk::Result::ERROR_DEVICE_LOST)
    }

    pub(super) fn fence(&self, value: u64) -> std::io::Result<Option<OwnedFd>> {
        self.syncobj.fence(value)
    }
}

impl Drop for SharedTimeline {
    fn drop(&mut self) {
        unsafe { self.device.destroy_semaphore(self.binary, None) };
    }
}
