use super::Vulkan;
use ash::vk;

/// Command buffers submitted to the compositor's queue, each recorded again
/// only once its previous submission has finished.
pub(crate) struct Commands {
    device: ash::Device,
    queue: vk::Queue,
    pool: vk::CommandPool,
    slots: Vec<(vk::CommandBuffer, vk::Fence)>,
    next: usize,
}

// SAFETY: the pool and its buffers are recorded and submitted by one thread at
// a time; a build thread hands its commands to the compositor thread whole.
unsafe impl Send for Commands {}

impl Commands {
    pub fn new(vulkan: &Vulkan, count: u32) -> Result<Self, vk::Result> {
        let device = vulkan.device.clone();
        let pool = unsafe {
            device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
                    .queue_family_index(vulkan.family),
                None,
            )?
        };
        let mut commands = Self {
            device,
            queue: vulkan.queue,
            pool,
            slots: Vec::new(),
            next: 0,
        };
        let buffers = unsafe {
            commands.device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(pool)
                    .command_buffer_count(count),
            )?
        };
        for buffer in buffers {
            let fence = unsafe {
                commands.device.create_fence(
                    &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                    None,
                )?
            };
            commands.slots.push((buffer, fence));
        }
        Ok(commands)
    }

    /// Waits for the next buffer's previous submission and starts recording it.
    pub fn begin(&self) -> Result<vk::CommandBuffer, vk::Result> {
        let (buffer, fence) = self.slots[self.next];
        unsafe {
            self.device.wait_for_fences(&[fence], true, u64::MAX)?;
            self.device.begin_command_buffer(
                buffer,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
        }
        Ok(buffer)
    }

    /// Submits the buffer `begin` returned, signalling timeline `signals`.
    pub fn submit(&mut self, signals: &[(vk::Semaphore, u64)]) -> Result<(), vk::Result> {
        let (buffer, fence) = self.slots[self.next];
        let (semaphores, values): (Vec<_>, Vec<_>) = signals.iter().copied().unzip();
        let buffers = [buffer];
        let mut timeline =
            vk::TimelineSemaphoreSubmitInfo::default().signal_semaphore_values(&values);
        unsafe {
            self.device.end_command_buffer(buffer)?;
            self.device.reset_fences(&[fence])?;
            self.device.queue_submit(
                self.queue,
                &[vk::SubmitInfo::default()
                    .command_buffers(&buffers)
                    .signal_semaphores(&semaphores)
                    .push_next(&mut timeline)],
                fence,
            )?;
        }
        self.next = (self.next + 1) % self.slots.len();
        Ok(())
    }

    pub fn wait(&self) -> Result<(), vk::Result> {
        let fences = self
            .slots
            .iter()
            .map(|(_, fence)| *fence)
            .collect::<Vec<_>>();
        unsafe { self.device.wait_for_fences(&fences, true, u64::MAX) }
    }
}

impl Drop for Commands {
    fn drop(&mut self) {
        let _ = self.wait();
        unsafe {
            for (_, fence) in &self.slots {
                self.device.destroy_fence(*fence, None);
            }
            self.device.destroy_command_pool(self.pool, None);
        }
    }
}
