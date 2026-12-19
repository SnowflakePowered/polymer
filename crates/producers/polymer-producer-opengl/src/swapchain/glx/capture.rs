use super::bridge::Bridge;
use super::gl::*;
use crate::swapchain::GlBackend;
use ash::vk;
use polymer_os_linux::NativeWindow;
use polymer_presentation::producer::ExportDescriptor;
use polymer_presentation::swapchain::*;
use polymer_producer_vulkan::{
    ExportImageRing, ExportImageRingDesc, ExportImageSlot, ExportTimelineSemaphore,
};
use polymer_protocol::{ConsumerApi, ExternalImageKind, GraphicsHook, SurfaceId};
use std::os::fd::{BorrowedFd, IntoRawFd, OwnedFd};

const FORMAT: u32 = 28;

/// A binary semaphore shared by the bridge device and GL.
struct Link {
    semaphore: vk::Semaphore,
    gl: u32,
}

impl Link {
    fn new(gl: &Gl, bridge: &Bridge) -> Result<Self, String> {
        let (semaphore, descriptor) = bridge.binary().map_err(|error| error.to_string())?;
        let mut imported = 0;
        unsafe {
            (gl.gen_semaphores)(1, &mut imported);
            (gl.import_semaphore)(
                imported,
                GL_HANDLE_TYPE_OPAQUE_FD_EXT,
                descriptor.into_raw_fd(),
            );
        }
        Ok(Self {
            semaphore,
            gl: imported,
        })
    }
}

/// One shared image as a GL texture, with the semaphores that hand it
/// between GL and the bridge.
struct Slot {
    memory: u32,
    texture: u32,
    written: Link,
    writable: Link,
}

impl Slot {
    fn import(
        gl: &Gl,
        bridge: &Bridge,
        exported: &ExportImageSlot,
        extent: vk::Extent2D,
    ) -> Result<Self, String> {
        let size = unsafe {
            bridge
                .external
                .device
                .get_image_memory_requirements(exported.image())
                .size
        };
        let opaque = exported
            .opaque_handle()
            .ok_or("the shared image has no opaque descriptor")?;
        let descriptor: OwnedFd = unsafe { BorrowedFd::borrow_raw(opaque) }
            .try_clone_to_owned()
            .map_err(|error| error.to_string())?;
        let (mut memory, mut texture, mut previous) = (0, 0, 0);
        unsafe {
            (gl.create_memory_objects)(1, &mut memory);
            (gl.memory_object_parameter)(memory, GL_DEDICATED_MEMORY_OBJECT_EXT, &1);
            (gl.import_memory)(
                memory,
                size,
                GL_HANDLE_TYPE_OPAQUE_FD_EXT,
                descriptor.into_raw_fd(),
            );
            (gl.get_integer)(GL_TEXTURE_BINDING_2D, &mut previous);
            (gl.gen_textures)(1, &mut texture);
            (gl.bind_texture)(GL_TEXTURE_2D, texture);
            (gl.tex_parameter)(GL_TEXTURE_2D, GL_TEXTURE_TILING_EXT, GL_LINEAR_TILING_EXT);
            (gl.tex_storage_mem_2d)(
                GL_TEXTURE_2D,
                1,
                GL_RGBA8,
                extent.width as i32,
                extent.height as i32,
                memory,
                0,
            );
            (gl.bind_texture)(GL_TEXTURE_2D, previous as u32);
        }
        Ok(Self {
            memory,
            texture,
            written: Link::new(gl, bridge)?,
            writable: Link::new(gl, bridge)?,
        })
    }
}

pub(crate) struct FdCapture {
    binding: FixedSurfaceBinding,
    gl: Gl,
    framebuffer: u32,
    slots: Vec<Slot>,
    waits: Vec<u64>,
    handles: Vec<i64>,
    ring: ExportImageRing,
    ready: ExportTimelineSemaphore,
    released: ExportTimelineSemaphore,
    bridge: Bridge,
}

unsafe impl Send for FdCapture {}

impl GlBackend for FdCapture {
    unsafe fn load() -> Result<Gl, String> {
        unsafe { Gl::load() }
    }

    unsafe fn finish() {
        if let Ok(gl) = unsafe { Gl::load() } {
            unsafe { (gl.finish)() };
        }
    }
}

impl FdCapture {
    fn complete(&self) -> bool {
        let gl = &self.gl;
        let mut previous = 0;
        unsafe {
            (gl.get_integer)(GL_DRAW_FRAMEBUFFER_BINDING, &mut previous);
            (gl.bind_framebuffer)(GL_DRAW_FRAMEBUFFER, self.framebuffer);
        }
        let complete = self.slots.iter().all(|slot| unsafe {
            (gl.framebuffer_texture_2d)(
                GL_DRAW_FRAMEBUFFER,
                GL_COLOR_ATTACHMENT0,
                GL_TEXTURE_2D,
                slot.texture,
                0,
            );
            (gl.check_framebuffer)(GL_DRAW_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE
        });
        unsafe { (gl.bind_framebuffer)(GL_DRAW_FRAMEBUFFER, previous as u32) };
        complete
    }

    /// Copies the window's back buffer into `texture`, flipped so the
    /// image's first row is the top of the frame.
    fn blit(&self, texture: u32) {
        let extent = self.binding.extent();
        let (width, height) = NativeWindow(self.binding.window().handle as isize)
            .client_size()
            .unwrap_or((extent.width, extent.height));
        let _state = unsafe { BlitState::enter(self.gl, self.framebuffer, texture) };
        unsafe {
            (self.gl.blit_framebuffer)(
                0,
                0,
                width as i32,
                height as i32,
                0,
                extent.height as i32,
                extent.width as i32,
                0,
                GL_COLOR_BUFFER_BIT,
                GL_LINEAR,
            );
        }
    }
}

impl SwapchainBackend for FdCapture {
    type CreateInfo = Gl;
    type ApiAccess = u32;
    type AcquireToken = ImageSlot;
    type AcquireInfo = ();
    type PresentInfo = ();
    type Submission = u64;
    type UncertainWork = ImageSlot;
    type Error = String;

    fn probe(_: &Gl, _: &FixedSurfaceBinding, _: ConsumerApi) -> Result<BackendProfile, String> {
        Ok(BackendProfile {
            image_kind: ExternalImageKind::DmaBuf,
            format: FORMAT,
            image_count: 3,
        })
    }

    fn create(
        gl: Gl,
        binding: &FixedSurfaceBinding,
        profile: &BackendProfile,
    ) -> Result<Self, String> {
        let bridge = Bridge::open(gl.uuids())?;
        let extent = vk::Extent2D {
            width: binding.extent().width,
            height: binding.extent().height,
        };
        let ring = ExportImageRing::create(
            &bridge.external,
            ExportImageRingDesc {
                extent,
                format: vk::Format::R8G8B8A8_UNORM,
                slots: profile.image_count,
                usage: vk::ImageUsageFlags::empty(),
                queue_families: Vec::new(),
                linear: true,
            },
        )
        .map_err(|error| format!("shared image ring: {error}"))?;
        let timeline = || {
            ExportTimelineSemaphore::create(&bridge.external)
                .map_err(|error| format!("shared timeline: {error}"))
        };
        let (ready, released) = (timeline()?, timeline()?);
        let slots = ring
            .slots()
            .iter()
            .map(|slot| Slot::import(&gl, &bridge, slot, extent))
            .collect::<Result<Vec<_>, _>>()?;
        let mut framebuffer = 0;
        unsafe { (gl.gen_framebuffers)(1, &mut framebuffer) };
        let capture = Self {
            binding: binding.clone(),
            gl,
            framebuffer,
            waits: vec![0; slots.len()],
            handles: ring
                .slots()
                .iter()
                .map(ExportImageSlot::raw_handle)
                .collect(),
            slots,
            ring,
            ready,
            released,
            bridge,
        };
        if !capture.complete() {
            return Err("OpenGL shared images are not framebuffer-complete".into());
        }
        Ok(capture)
    }

    fn export_descriptor(&self) -> ExportDescriptor<'_> {
        let extent = self.binding.extent();
        ExportDescriptor {
            surface_id: SurfaceId(self.binding.logical_id()),
            adapter_luid: self.bridge.external.adapter_luid,
            dma_buf: self.ring.layout(),
            source_window: self.binding.window().handle as i64,
            hook: GraphicsHook::OpenGl,
            width: extent.width,
            height: extent.height,
            format: FORMAT,
            image_kind: ExportImageRing::KIND,
            image_handles: &self.handles,
            timeline_semaphore_handle: self.ready.raw_handle(),
            consumer_semaphore_handle: self.released.raw_handle(),
            bottom_up: false,
        }
    }

    fn api_access(&self, slot: ImageSlot) -> u32 {
        self.slots[slot.index() as usize].texture
    }

    fn poll_acquire(
        &mut self,
        slot: ImageSlot,
        _: &ReusePrerequisite,
        _: &(),
    ) -> AcquirePoll<ImageSlot, ImageSlot, String> {
        let index = slot.index() as usize;
        if self.waits[index] == 0 {
            return AcquirePoll::Acquired(slot);
        }
        let target = &self.slots[index];
        let fence = match self.released.fence(self.waits[index]) {
            Ok(Some(fence)) => fence,
            Ok(None) => return AcquirePoll::Pending,
            Err(error) => return AcquirePoll::Failed(error.to_string()),
        };
        if let Err(error) = self.bridge.relay_fence(fence, target.writable.semaphore) {
            return AcquirePoll::Failed(error.to_string());
        }
        unsafe {
            (self.gl.wait_semaphore)(
                target.writable.gl,
                0,
                std::ptr::null(),
                1,
                &target.texture,
                &GL_LAYOUT_GENERAL_EXT,
            );
        }
        AcquirePoll::Acquired(slot)
    }

    fn submit_present(
        &mut self,
        token: ImageSlot,
        _: (),
        signal: PublicationSignal,
    ) -> SubmitOutcome<u64, ImageSlot, ImageSlot, String> {
        if token != signal.slot() {
            return SubmitOutcome::NotSubmitted {
                token,
                error: "OpenGL write token belongs to another slot".into(),
            };
        }
        let index = token.index() as usize;
        let target = &self.slots[index];
        self.blit(target.texture);
        unsafe {
            (self.gl.signal_semaphore)(
                target.written.gl,
                0,
                std::ptr::null(),
                1,
                &target.texture,
                &GL_LAYOUT_GENERAL_EXT,
            );
            (self.gl.flush)();
        }
        if let Err(error) = self
            .bridge
            .relay(
                (target.written.semaphore, 0),
                &self.ready.signals(signal.value()),
            )
            .and_then(|()| self.ready.publish(signal.value()))
        {
            return SubmitOutcome::Indeterminate {
                work: token,
                error: error.to_string(),
            };
        }
        self.waits[index] = signal.value();
        SubmitOutcome::Submitted(signal.value())
    }

    fn cancel_acquire(&mut self, _: ImageSlot) -> CancelOutcome<u64, ImageSlot, String> {
        CancelOutcome::Released
    }

    fn poll_progress(
        &mut self,
        submissions: &[SubmissionRef<'_, u64>],
    ) -> Result<BackendProgress, String> {
        let ready = self.ready.value().map_err(|error| error.to_string())?;
        Ok(BackendProgress {
            completed: submissions
                .iter()
                .filter(|submission| *submission.submission <= ready)
                .map(|submission| submission.slot)
                .collect(),
            released: self.released.value().map_err(|error| error.to_string())?,
            device_lost: false,
        })
    }

    fn poll_retirement(
        &mut self,
        work: &mut RetirementWork<Self>,
        _: RetireReason,
    ) -> RetirementProgress {
        work.acquired.clear();
        if !work.uncertain.is_empty() {
            return RetirementProgress::Quarantined;
        }
        match self.ready.value() {
            Err(_) => RetirementProgress::Quarantined,
            Ok(ready) if work.submissions.iter().any(|(_, value)| *value > ready) => {
                RetirementProgress::Pending
            }
            Ok(_) => RetirementProgress::Safe,
        }
    }
}

/// Saves the application's framebuffer state and targets the slot texture;
/// restores the application state when dropped.
struct BlitState {
    gl: Gl,
    read: i32,
    draw: i32,
    buffer: i32,
    scissor: bool,
    srgb: bool,
}

impl BlitState {
    unsafe fn enter(gl: Gl, framebuffer: u32, texture: u32) -> Self {
        let mut state = Self {
            gl,
            read: 0,
            draw: 0,
            buffer: 0,
            scissor: unsafe { (gl.is_enabled)(GL_SCISSOR_TEST) } != 0,
            srgb: unsafe { (gl.is_enabled)(GL_FRAMEBUFFER_SRGB) } != 0,
        };
        let mut double_buffered = 0;
        unsafe {
            (gl.get_integer)(GL_READ_FRAMEBUFFER_BINDING, &mut state.read);
            (gl.get_integer)(GL_DRAW_FRAMEBUFFER_BINDING, &mut state.draw);
            (gl.bind_framebuffer)(GL_READ_FRAMEBUFFER, 0);
            (gl.get_integer)(GL_READ_BUFFER, &mut state.buffer);
            (gl.get_integer)(GL_DOUBLEBUFFER, &mut double_buffered);
            (gl.read_buffer)(if double_buffered != 0 {
                GL_BACK
            } else {
                GL_FRONT
            });
            (gl.bind_framebuffer)(GL_DRAW_FRAMEBUFFER, framebuffer);
            (gl.framebuffer_texture_2d)(
                GL_DRAW_FRAMEBUFFER,
                GL_COLOR_ATTACHMENT0,
                GL_TEXTURE_2D,
                texture,
                0,
            );
            (gl.disable)(GL_SCISSOR_TEST);
            (gl.disable)(GL_FRAMEBUFFER_SRGB);
        }
        state
    }
}

impl Drop for BlitState {
    fn drop(&mut self) {
        let gl = &self.gl;
        unsafe {
            (gl.read_buffer)(self.buffer as u32);
            if self.scissor {
                (gl.enable)(GL_SCISSOR_TEST);
            }
            if self.srgb {
                (gl.enable)(GL_FRAMEBUFFER_SRGB);
            }
            (gl.bind_framebuffer)(GL_READ_FRAMEBUFFER, self.read as u32);
            (gl.bind_framebuffer)(GL_DRAW_FRAMEBUFFER, self.draw as u32);
        }
    }
}

impl Drop for FdCapture {
    fn drop(&mut self) {
        let gl = &self.gl;
        unsafe {
            (gl.delete_framebuffers)(1, &self.framebuffer);
            for slot in &self.slots {
                (gl.delete_textures)(1, &slot.texture);
                (gl.delete_memory_objects)(1, &slot.memory);
                (gl.delete_semaphores)(1, &slot.written.gl);
                (gl.delete_semaphores)(1, &slot.writable.gl);
            }
            (gl.finish)();
            let device = &self.bridge.external.device;
            let _ = device.device_wait_idle();
            for slot in &self.slots {
                device.destroy_semaphore(slot.written.semaphore, None);
                device.destroy_semaphore(slot.writable.semaphore, None);
            }
        }
    }
}
