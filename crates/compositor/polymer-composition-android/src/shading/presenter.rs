use super::gpu::{Canvas, Gpu, GpuResult, Imported, Quad};
use super::stage::ShaderStage;
use crate::surfaces::Area;
use ash::vk;
use ndk::hardware_buffer::{
    HardwareBuffer, HardwareBufferDesc, HardwareBufferRef, HardwareBufferUsage,
};
use ndk::hardware_buffer_format::HardwareBufferFormat;
use polymer_composition::{ShaderContent, ShaderControl, SurfaceGroupLayout, SurfaceShader};
use polymer_consumer_android::{Frame, Layer, LayerBuffer, Placement};
use polymer_renderer::{
    CompositingPlan, SurfacePlacement,
    renderer::{image_extent, shader::ShaderCanvas},
};
use std::{
    collections::{HashMap, hash_map::Entry},
    io,
    os::fd::OwnedFd,
    ptr::NonNull,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

const MEASURE_DELAY: Duration = Duration::from_millis(250);

/// A guest screen a shaded presenter composes.
#[derive(Clone, Copy)]
pub(crate) struct Member {
    pub surface_id: u64,
    pub width: u32,
    pub height: u32,
    pub quarter_turns: u8,
}

type Returns = mpsc::Sender<(usize, Option<OwnedFd>)>;

/// A shaded frame on its way to the display, returned to its ring once the
/// display stops reading it.
struct Shown {
    buffer: HardwareBufferRef,
    fence: Option<OwnedFd>,
    slot: usize,
    returns: Returns,
}

// SAFETY: hardware buffers are reference counted and thread-safe.
unsafe impl Send for Shown {}

impl LayerBuffer for Shown {
    fn hardware_buffer(&self) -> io::Result<*mut ndk_sys::AHardwareBuffer> {
        Ok(self.buffer.as_ptr())
    }

    fn take_fence(&mut self) -> Option<OwnedFd> {
        self.fence.take()
    }

    fn release(self: Box<Self>, fence: Option<OwnedFd>) {
        let Self {
            fence: ready,
            slot,
            returns,
            ..
        } = *self;
        let _ = returns.send((slot, fence.or(ready)));
    }
}

/// The buffers a shader draws into in turn, at one size.
struct Outputs {
    size: (u32, u32),
    slots: Vec<(HardwareBufferRef, Imported)>,
    free: Vec<(usize, Option<OwnedFd>)>,
    returns: (Returns, mpsc::Receiver<(usize, Option<OwnedFd>)>),
}

impl Outputs {
    const COUNT: usize = 4;

    unsafe fn new(gpu: &Arc<Gpu>, (width, height): (u32, u32)) -> GpuResult<Self> {
        let mut slots = Vec::with_capacity(Self::COUNT);
        for _ in 0..Self::COUNT {
            let buffer = HardwareBuffer::allocate(HardwareBufferDesc {
                width,
                height,
                layers: 1,
                format: HardwareBufferFormat::R8G8B8A8_UNORM,
                usage: HardwareBufferUsage::GPU_COLOR_OUTPUT
                    | HardwareBufferUsage::GPU_SAMPLED_IMAGE
                    | HardwareBufferUsage::COMPOSER_OVERLAY,
                stride: 0,
            })?;
            let pointer =
                NonNull::new(buffer.as_ptr().cast()).ok_or("the output buffer is null")?;
            let imported = unsafe { gpu.import(pointer, vk::ImageUsageFlags::COLOR_ATTACHMENT)? };
            slots.push((buffer, imported));
        }
        Ok(Self {
            size: (width, height),
            slots,
            free: (0..Self::COUNT).map(|slot| (slot, None)).collect(),
            returns: mpsc::channel(),
        })
    }

    /// A buffer the display no longer reads, with the fence to wait on
    /// before drawing into it.
    fn take(&mut self) -> Option<(usize, Option<OwnedFd>)> {
        self.free.extend(self.returns.1.try_iter());
        self.free.pop()
    }
}

/// The command buffer a presenter records each frame into, and what its
/// last submission waits on and signals.
struct Flight {
    pool: vk::CommandPool,
    command: vk::CommandBuffer,
    fence: vk::Fence,
    signal: vk::Semaphore,
    waits: Vec<vk::Semaphore>,
}

impl Flight {
    unsafe fn new(gpu: &Gpu) -> GpuResult<Self> {
        let device = &gpu.device;
        unsafe {
            let pool = device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
                    .queue_family_index(gpu.family),
                None,
            )?;
            let command = device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )?[0];
            let fence = device.create_fence(
                &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                None,
            )?;
            Ok(Self {
                pool,
                command,
                fence,
                signal: gpu.signalling()?,
                waits: Vec::new(),
            })
        }
    }

    /// Blocks until the last submission finished.
    unsafe fn settle(&mut self, gpu: &Gpu) -> GpuResult<()> {
        unsafe {
            gpu.device.wait_for_fences(&[self.fence], true, u64::MAX)?;
            for semaphore in self.waits.drain(..) {
                gpu.device.destroy_semaphore(semaphore, None);
            }
        }
        Ok(())
    }
}

/// One surface-control layer presenting a group of guest screens, or one
/// screen alone, through a shader preset. Until the preset is built, its
/// screens keep presenting directly.
pub(crate) struct Shaded {
    gpu: Arc<Gpu>,
    id: u64,
    stage: Option<ShaderStage>,
    built: Option<mpsc::Receiver<Result<ShaderStage, String>>>,
    parameters: Vec<(String, f32)>,
    passes: Option<usize>,
    measure_due: Option<Instant>,
    inputs: HashMap<u64, Frame>,
    imports: HashMap<u64, HashMap<usize, Imported>>,
    canvas: Option<Canvas>,
    outputs: Option<Outputs>,
    flight: Flight,
    last: Option<OwnedFd>,
    pub layer: Option<Layer>,
    area: Option<Area>,
    viewport: Option<[f32; 4]>,
    fresh: bool,
    stale: bool,
    wake: Arc<dyn Fn() + Send + Sync>,
    contents: mpsc::Sender<ShaderContent>,
}

impl Shaded {
    pub fn new(
        gpu: Arc<Gpu>,
        id: u64,
        wake: Arc<dyn Fn() + Send + Sync>,
        contents: mpsc::Sender<ShaderContent>,
    ) -> GpuResult<Self> {
        Ok(Self {
            flight: unsafe { Flight::new(&gpu)? },
            gpu,
            id,
            stage: None,
            built: None,
            parameters: Vec::new(),
            passes: None,
            measure_due: None,
            inputs: HashMap::new(),
            imports: HashMap::new(),
            canvas: None,
            outputs: None,
            last: None,
            layer: None,
            area: None,
            viewport: None,
            fresh: false,
            stale: false,
            wake,
            contents,
        })
    }

    /// Whether the preset is built and the presenter shows its output in
    /// place of its screens.
    pub fn active(&self) -> bool {
        self.stage.is_some()
    }

    pub fn control(&mut self, control: ShaderControl) {
        match control {
            ShaderControl::Attach(shader) => self.build(*shader),
            ShaderControl::Detach => {}
            ShaderControl::Parameter(name, value) => {
                if let Some(stage) = &self.stage {
                    stage.set_parameter(&name, value);
                }
                self.parameters.retain(|(existing, _)| *existing != name);
                self.parameters.push((name, value));
                self.arranged();
            }
            ShaderControl::Passes(passes) => {
                if let Some(stage) = &self.stage {
                    stage.set_passes_enabled(passes);
                }
                self.passes = Some(passes);
                self.arranged();
            }
        }
    }

    fn build(&mut self, shader: SurfaceShader) {
        let (sender, receiver) = mpsc::channel();
        self.parameters = shader.parameters;
        self.passes = shader.passes;
        self.built = Some(receiver);
        self.measure_due = None;
        let gpu = self.gpu.clone();
        let wake = self.wake.clone();
        let spawned = std::thread::Builder::new()
            .name("polymer-shader-build".to_owned())
            .spawn(move || {
                let built =
                    ShaderStage::build(&gpu, shader.pack, shader.viewport, shader.aspect_ratio);
                let _ = sender.send(built);
                wake();
            });
        if let Err(error) = spawned {
            tracing::error!("polymer: starting a shader build failed: {error}");
        }
    }

    /// Installs a preset that finished building; true when one was.
    pub fn install(&mut self) -> bool {
        let Some(built) = self.built.as_ref().and_then(|built| built.try_recv().ok()) else {
            return false;
        };
        self.built = None;
        let stage = match built {
            Ok(stage) => stage,
            Err(error) => {
                tracing::error!("polymer: compiling a shader preset failed: {error}");
                return false;
            }
        };
        for (name, value) in &self.parameters {
            stage.set_parameter(name, *value);
        }
        if let Some(passes) = self.passes {
            stage.set_passes_enabled(passes);
        }
        if let Err(error) = unsafe { self.flight.settle(&self.gpu) } {
            tracing::error!("polymer: waiting for a shaded frame failed: {error}");
        }
        self.stage = Some(stage);
        self.arranged();
        true
    }

    /// Redraws and remeasures after the layout or the preset's settings change.
    pub fn arranged(&mut self) {
        self.stale = true;
        if self.stage.is_some() || self.built.is_some() {
            self.measure_due = Some(Instant::now() + MEASURE_DELAY);
        }
    }

    pub fn pending(&self) -> bool {
        self.built.is_some()
            || self.measure_due.is_some()
            || self
                .stage
                .as_ref()
                .is_some_and(|stage| self.stale || stage.settling())
    }

    fn last_fence(&self) -> Option<OwnedFd> {
        self.last.as_ref().and_then(|fence| fence.try_clone().ok())
    }

    /// Holds `frame` as the newest image of `connection`, returning the one
    /// it replaces once the last submission stops reading it.
    pub fn feed(&mut self, connection: u64, frame: Frame) {
        if let Some(replaced) = self.inputs.insert(connection, frame) {
            replaced.release(self.last_fence());
        }
        self.fresh = true;
        self.stale = true;
    }

    pub fn input(&self, connection: u64) -> Option<&Frame> {
        self.inputs.get(&connection)
    }

    /// Lets go of a screen that left the presenter.
    pub fn forget(&mut self, connection: u64) {
        if let Some(frame) = self.inputs.remove(&connection) {
            frame.release(self.last_fence());
        }
        if self.imports.contains_key(&connection) {
            if let Err(error) = unsafe { self.flight.settle(&self.gpu) } {
                tracing::error!("polymer: waiting for a shaded frame failed: {error}");
            }
            self.imports.remove(&connection);
        }
        self.stale = true;
    }

    /// Moves the output into `area`, or hides it with `None`.
    pub fn place(&mut self, area: Option<Area>) {
        self.area = area;
        self.place_layer();
    }

    fn place_layer(&self) {
        let Some(layer) = &self.layer else {
            return;
        };
        let placement = self
            .area
            .zip(self.viewport)
            .zip(self.outputs.as_ref())
            .filter(|_| self.active())
            .map(|((area, viewport), outputs)| Placement {
                source: [0, 0, outputs.size.0 as i32, outputs.size.1 as i32],
                destination: area.map(viewport),
                transform: 0,
                alpha: area.opacity,
                z_order: area.z_order,
            });
        layer.place(placement);
    }

    fn measure(&mut self) {
        if self.measure_due.is_none_or(|due| Instant::now() < due) || self.built.is_some() {
            return;
        }
        let (Some(stage), Some(canvas), Some(outputs)) =
            (self.stage.as_mut(), &self.canvas, &self.outputs)
        else {
            return;
        };
        self.measure_due = None;
        let measured = unsafe { self.flight.settle(&self.gpu) }
            .and_then(|()| stage.measure(&self.gpu, canvas.image.size, outputs.size));
        match measured {
            Ok(content) => {
                let _ = self.contents.send(ShaderContent {
                    presenter: self.id,
                    content,
                });
                self.stale = true;
            }
            Err(error) => tracing::error!("polymer: measuring a shader preset failed: {error}"),
        }
    }

    /// Composes the screens of `layout` and shows them through the preset;
    /// true when a frame was submitted.
    pub fn present(
        &mut self,
        layout: Option<&SurfaceGroupLayout>,
        members: &HashMap<u64, Member>,
    ) -> GpuResult<bool> {
        self.measure();
        let settling = self.stage.as_ref().is_some_and(ShaderStage::settling);
        if !self.stale && !settling {
            return Ok(false);
        }
        let Some(layout) = layout else {
            return Ok(false);
        };
        unsafe { self.render(layout, members) }
    }

    fn plan(layout: &SurfaceGroupLayout, members: &HashMap<u64, Member>) -> (CompositingPlan, f32) {
        let placements = layout
            .members
            .iter()
            .filter_map(|member| {
                let surface = members.get(&member.connection)?;
                let mut placement = SurfacePlacement::new(
                    member.connection,
                    surface.surface_id,
                    member.rectangle,
                    member.corner_radius,
                );
                placement.content = member.placement;
                Some(placement)
            })
            .collect();
        let plan = CompositingPlan::new([0.0; 4], placements);
        let scale = plan
            .placements()
            .filter_map(|placement| {
                let member = members.get(&placement.connection)?;
                let image = image_extent(member.width, member.height, member.quarter_turns);
                let [left, top, right, bottom] = placement.content.destination;
                let [u0, v0, u1, v1] = placement.content.source;
                let horizontal = (u1 - u0) * image.width as f32 / (right - left).max(1.0);
                let vertical = (v1 - v0) * image.height as f32 / (bottom - top).max(1.0);
                Some(horizontal.max(vertical))
            })
            .reduce(f32::max)
            .unwrap_or(1.0);
        (plan, scale)
    }

    /// The quad drawing `placement`, in canvas pixels, from a buffer turned
    /// by `quarter_turns`.
    fn quad(placement: &SurfacePlacement, quarter_turns: u8, (width, height): (u32, u32)) -> Quad {
        let [left, top, right, bottom] = placement.content.destination;
        let clip = |value: f32, extent: u32| value / extent as f32 * 2.0 - 1.0;
        let [u0, v0, u1, v1] = placement.content.source;
        let corner = |u: f32, v: f32| match quarter_turns % 4 {
            1 => [1.0 - v, u],
            2 => [1.0 - u, 1.0 - v],
            3 => [v, 1.0 - u],
            _ => [u, v],
        };
        let ([a, b], [c, d], [e, f], [g, h]) = (
            corner(u0, v0),
            corner(u1, v0),
            corner(u0, v1),
            corner(u1, v1),
        );
        Quad {
            destination: [
                clip(left, width),
                -clip(top, height),
                clip(right, width),
                -clip(bottom, height),
            ],
            top: [a, b, c, d],
            bottom: [e, f, g, h],
            size: [right - left, bottom - top],
            radius: placement.corner_radius,
            opacity: placement.content.opacity,
        }
    }

    unsafe fn render(
        &mut self,
        layout: &SurfaceGroupLayout,
        members: &HashMap<u64, Member>,
    ) -> GpuResult<bool> {
        let gpu = self.gpu.clone();
        let Some(stage) = self.stage.as_mut() else {
            return Ok(false);
        };
        let (plan, scale) = Self::plan(layout, members);
        let extent = (layout.extent.width, layout.extent.height);
        let Some(canvas) = ShaderCanvas::new(&plan, scale, extent, stage.viewport) else {
            self.stale = false;
            return Ok(false);
        };
        unsafe { self.flight.settle(&gpu)? };
        if self
            .outputs
            .as_ref()
            .is_none_or(|outputs| outputs.size != canvas.output)
        {
            self.outputs = Some(unsafe { Outputs::new(&gpu, canvas.output)? });
        }
        if self
            .canvas
            .as_ref()
            .is_none_or(|existing| existing.image.size != canvas.canvas)
        {
            tracing::info!(input = ?canvas.canvas, output = ?canvas.output, "polymer: shader canvas");
            self.canvas = Some(unsafe { Canvas::new(&gpu, canvas.canvas)? });
        }
        let (Some(outputs), Some(target)) = (self.outputs.as_mut(), self.canvas.as_ref()) else {
            return Ok(false);
        };
        let Some((slot, released)) = outputs.take() else {
            return Ok(false);
        };

        let mut quads = Vec::new();
        let mut sources = Vec::<(u64, vk::Image)>::new();
        for placement in canvas.plan.placements() {
            let connection = placement.connection;
            let (Some(frame), Some(member)) =
                (self.inputs.get_mut(&connection), members.get(&connection))
            else {
                continue;
            };
            let buffer = NonNull::new(frame.hardware_buffer()?.cast())
                .ok_or("the guest frame has no buffer")?;
            let imported = match self
                .imports
                .entry(connection)
                .or_default()
                .entry(buffer.as_ptr() as usize)
            {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    entry.insert(unsafe { gpu.import(buffer, vk::ImageUsageFlags::SAMPLED)? })
                }
            };
            if !sources.iter().any(|(source, _)| *source == connection) {
                sources.push((connection, imported.image));
                if let Some(fence) = frame.take_fence() {
                    let semaphore = unsafe { gpu.waiting(fence)? };
                    self.flight.waits.push(semaphore);
                }
            }
            quads.push((
                imported.set,
                Self::quad(placement, member.quarter_turns, canvas.canvas),
            ));
        }
        if quads.is_empty() {
            outputs.free.push((slot, released));
            self.stale = false;
            return Ok(false);
        }
        let mut waits = self
            .flight
            .waits
            .iter()
            .map(|&semaphore| (semaphore, vk::PipelineStageFlags::FRAGMENT_SHADER))
            .collect::<Vec<_>>();
        if let Some(fence) = released {
            let semaphore = unsafe { gpu.waiting(fence)? };
            self.flight.waits.push(semaphore);
            waits.push((semaphore, vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT));
        }

        let command = self.flight.command;
        let output = &outputs.slots[slot].1;
        let timing = stage.clock.advance(std::mem::take(&mut self.fresh));
        unsafe {
            gpu.device
                .reset_command_buffer(command, vk::CommandBufferResetFlags::empty())?;
            gpu.device.begin_command_buffer(
                command,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            for &(_, image) in &sources {
                gpu.acquire(
                    command,
                    image,
                    (
                        vk::ImageLayout::GENERAL,
                        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    ),
                    vk::AccessFlags::SHADER_READ,
                    vk::PipelineStageFlags::FRAGMENT_SHADER,
                );
            }
            gpu.compose(command, target, &quads);
            gpu.acquire(
                command,
                output.image,
                (
                    vk::ImageLayout::UNDEFINED,
                    vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                ),
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            );
            stage.frame(command, &target.image, output, timing)?;
            gpu.release(
                command,
                output.image,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            );
            for &(_, image) in &sources {
                gpu.release(
                    command,
                    image,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::AccessFlags::SHADER_READ,
                    vk::PipelineStageFlags::FRAGMENT_SHADER,
                );
            }
            gpu.device.end_command_buffer(command)?;
            gpu.device.reset_fences(&[self.flight.fence])?;
            gpu.submit(command, &waits, &[self.flight.signal], self.flight.fence)?;
        }
        let ready = unsafe { gpu.exported(self.flight.signal)? };
        self.last = ready.as_ref().map(OwnedFd::try_clone).transpose()?;
        let shown = Shown {
            buffer: outputs.slots[slot].0.clone(),
            fence: ready,
            slot,
            returns: outputs.returns.0.clone(),
        };
        self.viewport = Some(canvas.viewport);
        self.stale = false;
        self.place_layer();
        match &self.layer {
            Some(layer) => layer.present(shown)?,
            None => LayerBuffer::release(Box::new(shown), None),
        }
        Ok(true)
    }
}

impl Drop for Shaded {
    fn drop(&mut self) {
        if let Err(error) = unsafe { self.flight.settle(&self.gpu) } {
            tracing::error!("polymer: waiting for a shaded frame failed: {error}");
        }
        for (_, frame) in self.inputs.drain() {
            frame.release(None);
        }
        self.layer = None;
        let device = &self.gpu.device;
        unsafe {
            device.destroy_semaphore(self.flight.signal, None);
            device.destroy_fence(self.flight.fence, None);
            device.destroy_command_pool(self.flight.pool, None);
        }
    }
}
