#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use self::linux::SharedTimeline;
#[cfg(windows)]
use self::windows::SharedTimeline;
use crate::ExternalDevice;
use ash::vk;

/// Timeline semaphore the producer shares with the consumer.
pub(crate) struct ExportTimelineSemaphore {
    device: ash::Device,
    semaphore: vk::Semaphore,
    shared: SharedTimeline,
}

impl ExportTimelineSemaphore {
    pub(crate) fn create(external: &ExternalDevice) -> Result<Self, vk::Result> {
        let device = &external.device;
        let mut timeline = vk::SemaphoreTypeCreateInfo::default()
            .semaphore_type(vk::SemaphoreType::TIMELINE)
            .initial_value(0);
        let info = vk::SemaphoreCreateInfo::default().push_next(&mut timeline);
        #[cfg(target_os = "linux")]
        let mut export = SharedTimeline::export_info();
        #[cfg(target_os = "linux")]
        let info = info.push_next(&mut export);
        let semaphore = unsafe { device.create_semaphore(&info, None)? };
        match SharedTimeline::share(external, semaphore) {
            Ok(shared) => Ok(Self {
                device: device.clone(),
                semaphore,
                shared,
            }),
            Err(error) => {
                unsafe { device.destroy_semaphore(semaphore, None) };
                Err(error)
            }
        }
    }
    pub(crate) fn semaphore(&self) -> vk::Semaphore {
        self.semaphore
    }
    pub(crate) fn raw_handle(&self) -> i64 {
        self.shared.raw_handle()
    }
    pub(crate) fn wait(&self, value: u64, timeout: u64) -> Result<(), vk::Result> {
        let semaphores = [self.semaphore];
        let values = [value];
        unsafe {
            self.device.wait_semaphores(
                &vk::SemaphoreWaitInfo::default()
                    .semaphores(&semaphores)
                    .values(&values),
                timeout,
            )
        }
    }
}

impl Drop for ExportTimelineSemaphore {
    fn drop(&mut self) {
        unsafe { self.device.destroy_semaphore(self.semaphore, None) };
    }
}
