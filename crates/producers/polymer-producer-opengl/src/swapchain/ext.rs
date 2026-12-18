use super::*;
use crate::{
    interop::{
        GL_COLOR_ATTACHMENT0, GL_COLOR_BUFFER_BIT, GL_DRAW_FRAMEBUFFER,
        GL_DRAW_FRAMEBUFFER_BINDING, GL_NEAREST, GL_READ_FRAMEBUFFER, GL_READ_FRAMEBUFFER_BINDING,
        GL_SCISSOR_TEST, GL_TEXTURE_2D, glDisable, glEnable, glGetIntegerv, glIsEnabled,
        memory_object_win32::{ExternalImage, GL_DEVICE_LUID_EXT, GlFunctions},
    },
    timeline::Timeline,
};
use polymer_presentation::producer::ExportDescriptor;
use polymer_presentation::producer::d3d12::D3d12Adapter;
use polymer_protocol::{AdapterLuid, ConsumerApi, ExternalImageKind, GraphicsHook, SurfaceId};
use windows::Win32::Graphics::{
    Direct3D12::{ID3D12Device, ID3D12Fence},
    Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM,
};

pub(super) struct ExtCapture {
    binding: FixedSurfaceBinding,
    functions: GlFunctions,
    framebuffer: u32,
    images: Vec<ExternalImage>,
    waits: Vec<u64>,
    handles: Vec<i64>,
    adapter_luid: AdapterLuid,
    device: ID3D12Device,
    ready: Timeline,
    consumer: Timeline,
}

unsafe impl Send for ExtCapture {}

impl GlBackend for ExtCapture {
    unsafe fn load() -> Result<GlFunctions, String> {
        unsafe { GlFunctions::load() }.ok_or_else(|| {
            "GL_EXT_memory_object_win32 and GL_EXT_semaphore_win32 are unavailable".into()
        })
    }

    unsafe fn finish() {
        unsafe { crate::interop::glFinish() };
    }
}

impl SwapchainBackend for ExtCapture {
    type CreateInfo = GlFunctions;
    type ApiAccess = u32;
    type AcquireToken = ImageSlot;
    type AcquireInfo = ();
    type PresentInfo = ();
    type Submission = FenceSubmission<ID3D12Fence>;
    type UncertainWork = ImageSlot;
    type Error = String;

    fn probe(
        _: &GlFunctions,
        _: &FixedSurfaceBinding,
        _: ConsumerApi,
    ) -> Result<BackendProfile, String> {
        Ok(BackendProfile {
            image_kind: ExternalImageKind::D3d12Resource,
            format: DXGI_FORMAT_R8G8B8A8_UNORM.0 as u32,
            image_count: 3,
        })
    }

    fn create(
        functions: GlFunctions,
        binding: &FixedSurfaceBinding,
        profile: &BackendProfile,
    ) -> Result<Self, String> {
        let mut luid_bytes = [0u8; 8];
        unsafe { (functions.get_unsigned_byte)(GL_DEVICE_LUID_EXT, luid_bytes.as_mut_ptr()) };
        let adapter_luid = AdapterLuid {
            low_part: u32::from_le_bytes(luid_bytes[..4].try_into().expect("four bytes")),
            high_part: i32::from_le_bytes(luid_bytes[4..].try_into().expect("four bytes")),
        };
        let device = D3d12Adapter::device(adapter_luid).map_err(|error| {
            format!(
                "D3D12 device for OpenGL LUID {:08x}:{:08x}: {error}",
                adapter_luid.high_part as u32, adapter_luid.low_part
            )
        })?;
        let extent = binding.extent();
        let images = (0..profile.image_count)
            .map(|_| unsafe {
                ExternalImage::new(&device, &functions, extent.width, extent.height)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let ready = unsafe { Timeline::new(&device, &functions) }?;
        let consumer = unsafe { Timeline::new(&device, &functions) }?;
        let mut framebuffer = 0;
        unsafe {
            (functions.gen_framebuffers)(1, &mut framebuffer);
        }
        let capture = Self {
            binding: binding.clone(),
            functions,
            framebuffer,
            waits: vec![0; images.len()],
            handles: images
                .iter()
                .map(|image| image.shared.raw_handle() as i64)
                .collect(),
            images,
            adapter_luid,
            device,
            ready,
            consumer,
        };
        let mut previous_draw = 0;
        unsafe {
            glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING, &mut previous_draw);
            (functions.bind_framebuffer)(GL_DRAW_FRAMEBUFFER, framebuffer);
        }
        let complete = capture.images.iter().all(|image| unsafe {
            (functions.framebuffer_texture_2d)(
                GL_DRAW_FRAMEBUFFER,
                GL_COLOR_ATTACHMENT0,
                GL_TEXTURE_2D,
                image.texture,
                0,
            );
            (functions.check_framebuffer)(GL_DRAW_FRAMEBUFFER) == 0x8CD5 // GL_FRAMEBUFFER_COMPLETE
        });
        unsafe { (functions.bind_framebuffer)(GL_DRAW_FRAMEBUFFER, previous_draw as u32) };
        if !complete {
            return Err("OpenGL EXT shared images are not framebuffer-complete".into());
        }
        Ok(capture)
    }

    fn export_descriptor(&self) -> ExportDescriptor<'_> {
        let extent = self.binding.extent();
        ExportDescriptor {
            surface_id: SurfaceId(self.binding.logical_id()),
            adapter_luid: self.adapter_luid,
            device_uuids: polymer_protocol::DeviceUuids::default(),
            source_window: self.binding.window().handle as i64,
            hook: GraphicsHook::OpenGl,
            width: extent.width,
            height: extent.height,
            format: DXGI_FORMAT_R8G8B8A8_UNORM.0 as u32,
            image_kind: ExternalImageKind::D3d12Resource,
            image_handles: &self.handles,
            timeline_semaphore_handle: self.ready.handle().0 as i64,
            consumer_semaphore_handle: self.consumer.handle().0 as i64,
            bottom_up: true,
        }
    }

    fn api_access(&self, slot: ImageSlot) -> u32 {
        self.images[slot.index() as usize].texture
    }

    fn poll_acquire(
        &mut self,
        slot: ImageSlot,
        _: &ReusePrerequisite,
        _: &(),
    ) -> AcquirePoll<ImageSlot, ImageSlot, String> {
        let index = slot.index() as usize;
        unsafe {
            self.consumer
                .wait(self.images[index].texture, self.waits[index])
        };
        AcquirePoll::Acquired(slot)
    }

    fn submit_present(
        &mut self,
        token: ImageSlot,
        _: (),
        signal: PublicationSignal,
    ) -> SubmitOutcome<FenceSubmission<ID3D12Fence>, ImageSlot, ImageSlot, String> {
        if token != signal.slot() {
            return SubmitOutcome::NotSubmitted {
                token,
                error: "OpenGL write token belongs to another slot".into(),
            };
        }
        let index = token.index() as usize;
        let texture = self.images[index].texture;
        let extent = self.binding.extent();
        {
            let _state =
                unsafe { BlitStateGuard::enter(self.functions, self.framebuffer, texture) };
            unsafe {
                (self.functions.blit_framebuffer)(
                    0,
                    0,
                    extent.width as i32,
                    extent.height as i32,
                    0,
                    0,
                    extent.width as i32,
                    extent.height as i32,
                    GL_COLOR_BUFFER_BIT,
                    GL_NEAREST,
                );
            }
        }
        unsafe { self.ready.signal(&self.functions, texture, signal.value()) };
        self.waits[index] = signal.value();
        SubmitOutcome::Submitted(FenceSubmission {
            fence: self.ready.fence().clone(),
            value: signal.value(),
        })
    }

    fn cancel_acquire(
        &mut self,
        _: ImageSlot,
    ) -> CancelOutcome<FenceSubmission<ID3D12Fence>, ImageSlot, String> {
        CancelOutcome::Released
    }

    fn poll_progress(
        &mut self,
        submissions: &[SubmissionRef<'_, FenceSubmission<ID3D12Fence>>],
    ) -> Result<BackendProgress, String> {
        Ok(FenceSubmission::progress(
            self.consumer.fence(),
            || unsafe { self.device.GetDeviceRemovedReason() }.is_err(),
            submissions,
        ))
    }

    fn poll_retirement(
        &mut self,
        work: &mut RetirementWork<Self>,
        _: RetireReason,
    ) -> RetirementProgress {
        work.acquired.clear();
        if !work.uncertain.is_empty() || unsafe { self.device.GetDeviceRemovedReason() }.is_err() {
            return RetirementProgress::Quarantined;
        }
        let mut progress = RetirementProgress::Safe;
        for (_, submission) in &work.submissions {
            match submission.fence.completed_value() {
                u64::MAX => return RetirementProgress::Quarantined,
                value if value < submission.value => progress = RetirementProgress::Pending,
                _ => {}
            }
        }
        progress
    }
}

/// Saves the application's framebuffer state and targets the slot texture;
/// restores the application state when dropped.
struct BlitStateGuard {
    functions: GlFunctions,
    read: i32,
    draw: i32,
    buffer: i32,
    scissor: bool,
    srgb: bool,
}

impl BlitStateGuard {
    unsafe fn enter(functions: GlFunctions, framebuffer: u32, texture: u32) -> Self {
        let mut read = 0;
        let mut draw = 0;
        let mut buffer = 0;
        let mut double_buffered = 0;
        let scissor = unsafe { glIsEnabled(GL_SCISSOR_TEST) } != 0;
        let srgb = unsafe { glIsEnabled(crate::interop::GL_FRAMEBUFFER_SRGB) } != 0;
        unsafe {
            glGetIntegerv(GL_READ_FRAMEBUFFER_BINDING, &mut read);
            glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING, &mut draw);
            (functions.bind_framebuffer)(GL_READ_FRAMEBUFFER, 0);
            (functions.bind_framebuffer)(GL_DRAW_FRAMEBUFFER, 0);
            glGetIntegerv(crate::interop::GL_READ_BUFFER, &mut buffer);
            glGetIntegerv(crate::interop::GL_DOUBLEBUFFER, &mut double_buffered);
            crate::interop::glReadBuffer(if double_buffered != 0 {
                crate::interop::GL_BACK
            } else {
                crate::interop::GL_FRONT
            });
            (functions.bind_framebuffer)(GL_DRAW_FRAMEBUFFER, framebuffer);
            (functions.framebuffer_texture_2d)(
                GL_DRAW_FRAMEBUFFER,
                GL_COLOR_ATTACHMENT0,
                GL_TEXTURE_2D,
                texture,
                0,
            );
            if scissor {
                glDisable(GL_SCISSOR_TEST);
            }
            if srgb {
                glDisable(crate::interop::GL_FRAMEBUFFER_SRGB);
            }
        }
        Self {
            functions,
            read,
            draw,
            buffer,
            scissor,
            srgb,
        }
    }
}

impl Drop for BlitStateGuard {
    fn drop(&mut self) {
        unsafe {
            crate::interop::glReadBuffer(self.buffer as u32);
            if self.scissor {
                glEnable(GL_SCISSOR_TEST);
            }
            if self.srgb {
                glEnable(crate::interop::GL_FRAMEBUFFER_SRGB);
            }
            (self.functions.bind_framebuffer)(GL_READ_FRAMEBUFFER, self.read as u32);
            (self.functions.bind_framebuffer)(GL_DRAW_FRAMEBUFFER, self.draw as u32);
        }
    }
}

impl Drop for ExtCapture {
    fn drop(&mut self) {
        unsafe {
            (self.functions.delete_framebuffers)(1, &self.framebuffer);
        }
    }
}
