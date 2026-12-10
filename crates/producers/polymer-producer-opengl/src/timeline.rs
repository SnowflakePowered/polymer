//! Imported D3D12 fence timelines used to coordinate the image ring.

use crate::interop::{
    Gluint,
    memory_object_win32::{
        GL_D3D12_FENCE_VALUE_EXT, GL_HANDLE_TYPE_D3D12_FENCE_EXT, GL_LAYOUT_GENERAL_EXT,
        GlFunctions,
    },
};
use polymer_presentation::producer::d3d12::{SharedD3d12Error, SharedD3d12Fence};
use windows::Win32::{Foundation::HANDLE, Graphics::Direct3D12::ID3D12Device};

pub(crate) struct Timeline {
    shared: SharedD3d12Fence,
    semaphore: Gluint,
    functions: GlFunctions,
}

unsafe impl Send for Timeline {}

impl Timeline {
    pub(crate) unsafe fn new(
        device: &ID3D12Device,
        functions: &GlFunctions,
    ) -> Result<Self, String> {
        let shared = SharedD3d12Fence::new(device).map_err(|error| match error {
            SharedD3d12Error::Share(error) => format!("CreateSharedHandle(fence): {error}"),
            SharedD3d12Error::Create(error) => format!("ID3D12Device::CreateFence: {error}"),
            SharedD3d12Error::Missing => "ID3D12Device::CreateFence returned no fence".into(),
        })?;
        let mut semaphore = 0;
        unsafe {
            (functions.gen_semaphores)(1, &mut semaphore);
            (functions.import_semaphore)(
                semaphore,
                GL_HANDLE_TYPE_D3D12_FENCE_EXT,
                shared.raw_handle() as *mut _,
            );
        }
        Ok(Self {
            shared,
            semaphore,
            functions: *functions,
        })
    }

    pub(crate) fn handle(&self) -> HANDLE {
        HANDLE(self.shared.raw_handle() as *mut _)
    }

    pub(crate) unsafe fn completed_value(&self) -> u64 {
        unsafe { self.shared.fence.GetCompletedValue() }
    }

    pub(crate) unsafe fn signal(&self, functions: &GlFunctions, texture: Gluint, value: u64) {
        let layout = GL_LAYOUT_GENERAL_EXT;
        unsafe {
            (functions.semaphore_parameter)(self.semaphore, GL_D3D12_FENCE_VALUE_EXT, &value);
            (functions.signal_semaphore)(self.semaphore, 0, std::ptr::null(), 1, &texture, &layout);
        }
    }

    /// Reacquire external image access after the consumer releases this slot.
    pub(crate) unsafe fn wait(&self, texture: Gluint, value: u64) {
        if value == 0 {
            return;
        }
        unsafe {
            (self.functions.semaphore_parameter)(self.semaphore, GL_D3D12_FENCE_VALUE_EXT, &value);
            (self.functions.wait_semaphore)(
                self.semaphore,
                0,
                std::ptr::null(),
                1,
                &texture,
                &GL_LAYOUT_GENERAL_EXT,
            );
        }
    }
}

impl Drop for Timeline {
    fn drop(&mut self) {
        unsafe {
            (self.functions.delete_semaphores)(1, &self.semaphore);
        }
    }
}
