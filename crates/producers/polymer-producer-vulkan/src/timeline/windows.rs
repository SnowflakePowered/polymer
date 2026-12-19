use crate::ExternalDevice;
use ash::vk;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use windows::Win32::Graphics::Direct3D12::ID3D12Fence;

/// The shared D3D12 fence the timeline imports, used by both consumers.
pub(super) struct SharedTimeline {
    device: ash::Device,
    handle: OwnedHandle,
    _fence: ID3D12Fence,
}

impl SharedTimeline {
    pub(super) fn share(
        external: &ExternalDevice,
        semaphore: vk::Semaphore,
    ) -> Result<Self, vk::Result> {
        let d3d12 = crate::d3d12_interop::create_device(external.adapter_luid)?;
        let shared = crate::d3d12_interop::create_fence(&d3d12)?;
        let import = vk::ImportSemaphoreWin32HandleInfoKHR::default()
            .semaphore(semaphore)
            .handle_type(vk::ExternalSemaphoreHandleTypeFlags::D3D12_FENCE)
            .handle(shared.handle.as_raw_handle() as _);
        let result =
            unsafe { (external.import_semaphore_win32_handle)(external.device.handle(), &import) };
        if result != vk::Result::SUCCESS {
            return Err(result);
        }
        Ok(Self {
            device: external.device.clone(),
            handle: shared.handle,
            _fence: shared.fence,
        })
    }

    pub(super) fn raw_handle(&self) -> i64 {
        self.handle.as_raw_handle() as i64
    }

    pub(super) fn carrier(&self) -> Option<vk::Semaphore> {
        None
    }

    pub(super) fn publish(&self, _value: u64) -> Result<(), vk::Result> {
        Ok(())
    }

    pub(super) fn wait(
        &self,
        semaphore: vk::Semaphore,
        value: u64,
        timeout: u64,
    ) -> Result<(), vk::Result> {
        let semaphores = [semaphore];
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

    pub(super) fn value(&self, semaphore: vk::Semaphore) -> Result<u64, vk::Result> {
        unsafe { self.device.get_semaphore_counter_value(semaphore) }
    }
}
