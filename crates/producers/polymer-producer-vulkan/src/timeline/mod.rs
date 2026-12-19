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
pub struct ExportTimelineSemaphore {
    device: ash::Device,
    semaphore: vk::Semaphore,
    shared: SharedTimeline,
}

impl ExportTimelineSemaphore {
    pub fn create(external: &ExternalDevice) -> Result<Self, vk::Result> {
        let device = &external.device;
        let mut timeline = vk::SemaphoreTypeCreateInfo::default()
            .semaphore_type(vk::SemaphoreType::TIMELINE)
            .initial_value(0);
        let info = vk::SemaphoreCreateInfo::default().push_next(&mut timeline);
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
    pub fn semaphore(&self) -> vk::Semaphore {
        self.semaphore
    }
    pub fn raw_handle(&self) -> i64 {
        self.shared.raw_handle()
    }
    /// The semaphores a submission signals to reach `value`; publish the
    /// value once it is submitted.
    pub fn signals(&self, value: u64) -> Vec<(vk::Semaphore, u64)> {
        std::iter::once((self.semaphore, value))
            .chain(self.shared.carrier().map(|carrier| (carrier, 0)))
            .collect()
    }

    pub fn publish(&self, value: u64) -> Result<(), vk::Result> {
        self.shared.publish(value)
    }

    pub fn wait(&self, value: u64, timeout: u64) -> Result<(), vk::Result> {
        self.shared.wait(self.semaphore, value, timeout)
    }

    /// The highest value the consumer has signalled.
    pub fn value(&self) -> Result<u64, vk::Result> {
        self.shared.value(self.semaphore)
    }

    /// A sync file that signals with `value`, for waits on another device,
    /// or `None` until work that reaches `value` is submitted.
    #[cfg(target_os = "linux")]
    pub fn fence(&self, value: u64) -> std::io::Result<Option<std::os::fd::OwnedFd>> {
        self.shared.fence(value)
    }
}

impl Drop for ExportTimelineSemaphore {
    fn drop(&mut self) {
        unsafe { self.device.destroy_semaphore(self.semaphore, None) };
    }
}
