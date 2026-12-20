use crate::gpu::{Gpu, Vulkan};
use crate::video::{VideoSurface, Wake};
use ash::vk;
use polymer_composition::{SurfaceLayer, VideoControl, VideoSink, VideoSource};
use polymer_consumer_vulkan::ImportedImageRing;
use polymer_ipc::StreamReady;
use polymer_protocol::FrameReady;
use polymer_renderer::ReceivedSurface;
use polymer_renderer::renderer::frame_ownership::{Retention, SurfaceFrames};
use polymer_surface::SurfaceOffer;
use std::{collections::HashMap, error::Error};
use vello::wgpu::{self, hal};

struct Stream {
    binds: Vec<wgpu::BindGroup>,
    textures: Vec<wgpu::Texture>,
    ring: ImportedImageRing,
    stream: StreamReady,
    quarter_turns: u8,
    frames: SurfaceFrames,
    held: Option<u32>,
}

impl Stream {
    fn ownership(&self, slot: u32, acquire: bool, family: u32) -> vk::ImageMemoryBarrier<'static> {
        let (layouts, families) = if acquire {
            (
                (
                    vk::ImageLayout::GENERAL,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                ),
                (vk::QUEUE_FAMILY_FOREIGN_EXT, family),
            )
        } else {
            (
                (
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::ImageLayout::GENERAL,
                ),
                (family, vk::QUEUE_FAMILY_FOREIGN_EXT),
            )
        };
        vk::ImageMemoryBarrier::default()
            .image(self.ring.image(slot).unwrap_or_default())
            .old_layout(layouts.0)
            .new_layout(layouts.1)
            .src_queue_family_index(families.0)
            .dst_queue_family_index(families.1)
            .dst_access_mask(if acquire {
                vk::AccessFlags::SHADER_READ
            } else {
                vk::AccessFlags::empty()
            })
            .subresource_range(
                vk::ImageSubresourceRange::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .level_count(1)
                    .layer_count(1),
            )
    }

    /// Holds the newest frame's slot and hands back the one it replaces.
    fn latch(
        &mut self,
        barriers: &mut Vec<vk::ImageMemoryBarrier<'static>>,
        family: u32,
    ) -> Option<u64> {
        let frame = self.frames.pending()?;
        let release = self.frames.release_value(Retention::Retained);
        if self.held != Some(frame.slot) {
            barriers.extend(self.held.map(|slot| self.ownership(slot, false, family)));
            barriers.push(self.ownership(frame.slot, true, family));
            self.held = Some(frame.slot);
        }
        self.frames.commit(Retention::Retained);
        release
    }

    fn received(&self, connection: u64) -> Option<ReceivedSurface> {
        Some(ReceivedSurface {
            connection,
            surface_id: self.stream.surface_id.0,
            target_window: self.stream.source_window,
            image_extent: polymer_renderer::renderer::image_extent(
                self.stream.width,
                self.stream.height,
                self.quarter_turns,
            ),
            quarter_turns: self.quarter_turns,
            flip_y: false,
            frame: self.frames.frame()?,
        })
    }
}

/// Captured streams imported into the compositor's device. Each holds the
/// slot it last drew until a newer frame replaces it.
pub(crate) struct Surfaces {
    streams: HashMap<u64, Stream>,
    videos: HashMap<u64, VideoSurface>,
    wake: Wake,
    layers: Vec<SurfaceLayer>,
    vulkan: Option<Vulkan>,
    pool: vk::CommandPool,
    command: vk::CommandBuffer,
    fence: vk::Fence,
}

impl Surfaces {
    pub fn new(gpu: &Gpu, wake: Wake) -> Result<Self, vk::Result> {
        let mut surfaces = Self {
            streams: HashMap::new(),
            videos: HashMap::new(),
            wake,
            layers: Vec::new(),
            vulkan: gpu.capture.then(|| gpu.vulkan()).flatten(),
            pool: vk::CommandPool::null(),
            command: vk::CommandBuffer::null(),
            fence: vk::Fence::null(),
        };
        let Some(vulkan) = &surfaces.vulkan else {
            return Ok(surfaces);
        };
        unsafe {
            surfaces.pool = vulkan.device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
                    .queue_family_index(vulkan.family),
                None,
            )?;
            surfaces.command = vulkan.device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(surfaces.pool)
                    .command_buffer_count(1),
            )?[0];
            surfaces.fence = vulkan.device.create_fence(
                &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                None,
            )?;
        }
        Ok(surfaces)
    }

    pub fn matches(&self, offer: &SurfaceOffer) -> bool {
        self.vulkan.as_ref().is_some_and(|vulkan| {
            offer.fd_resources().is_some()
                && polymer_consumer_vulkan::physical_device_matches(
                    &vulkan.instance,
                    vulkan.physical_device,
                    offer.stream(),
                )
        })
    }

    pub fn import(
        &mut self,
        gpu: &Gpu,
        offer: &SurfaceOffer,
        quarter_turns: u8,
    ) -> Result<(), Box<dyn Error>> {
        let vulkan = self
            .vulkan
            .as_ref()
            .ok_or("captured surfaces need external fd sharing")?;
        let resources = offer
            .fd_resources()
            .ok_or("the stream carried no descriptors")?;
        let ring = ImportedImageRing::import_into(
            &vulkan.instance,
            vulkan.device.clone(),
            vulkan.physical_device,
            offer.stream(),
            &resources,
        )?;
        let textures = ring
            .images()
            .iter()
            .map(|&image| Self::wrap(gpu, &ring, image))
            .collect::<Result<Vec<_>, _>>()?;
        self.remove(offer.connection_id());
        self.streams.insert(
            offer.connection_id(),
            Stream {
                binds: textures
                    .iter()
                    .map(|texture| gpu.bind(texture, &gpu.linear))
                    .collect(),
                textures,
                ring,
                stream: *offer.stream(),
                quarter_turns,
                frames: SurfaceFrames::default(),
                held: None,
            },
        );
        Ok(())
    }

    fn wrap(
        gpu: &Gpu,
        ring: &ImportedImageRing,
        image: vk::Image,
    ) -> Result<wgpu::Texture, Box<dyn Error>> {
        let format = match ring.format {
            vk::Format::B8G8R8A8_UNORM => wgpu::TextureFormat::Bgra8Unorm,
            vk::Format::R8G8B8A8_UNORM => wgpu::TextureFormat::Rgba8Unorm,
            vk::Format::A2B10G10R10_UNORM_PACK32 => wgpu::TextureFormat::Rgb10a2Unorm,
            vk::Format::R16G16B16A16_SFLOAT => wgpu::TextureFormat::Rgba16Float,
            _ => return Err(format!("unsupported captured format {:?}", ring.format).into()),
        };
        let size = wgpu::Extent3d {
            width: ring.width,
            height: ring.height,
            depth_or_array_layers: 1,
        };
        let device = unsafe { gpu.device.as_hal::<hal::api::Vulkan>() }
            .ok_or("the compositor device is not Vulkan")?;
        let raw = unsafe {
            device.texture_from_raw(
                image,
                &hal::TextureDescriptor {
                    label: Some("polymer captured surface"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUses::RESOURCE,
                    memory_flags: hal::MemoryFlags::empty(),
                    view_formats: Vec::new(),
                },
                Some(Box::new(|| {})),
                hal::vulkan::TextureMemory::External,
            )
        };
        drop(device);
        Ok(unsafe {
            gpu.device.create_texture_from_hal::<hal::api::Vulkan>(
                raw,
                &wgpu::TextureDescriptor {
                    label: Some("polymer captured surface"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::TextureUses::RESOURCE,
            )
        })
    }

    pub fn remove(&mut self, connection: u64) {
        let (Some(mut stream), Some(family)) = (
            self.streams.remove(&connection),
            self.vulkan.as_ref().map(|vulkan| vulkan.family),
        ) else {
            return;
        };
        let barriers = stream
            .held
            .take()
            .map(|slot| stream.ownership(slot, false, family));
        if let Err(error) = self.submit(barriers.as_slice(), &[]) {
            tracing::warn!(%error, "polymer: could not hand a removed stream back");
        }
        let Some(vulkan) = &self.vulkan else {
            return;
        };
        drop(stream.binds);
        drop(stream.textures);
        if let Err(error) = unsafe { vulkan.device.device_wait_idle() }.and_then(|()| {
            let received = stream.frames.frame().map_or(0, |frame| frame.sync_value);
            stream.ring.release_all_idle(received)
        }) {
            tracing::warn!(%error, "polymer: could not release a removed stream");
        }
    }

    pub fn clear(&mut self) {
        let connections = self.streams.keys().copied().collect::<Vec<_>>();
        for connection in connections {
            self.remove(connection);
        }
    }

    pub fn set_latest(&mut self, connection: u64, frame: FrameReady) {
        if let Some(stream) = self.streams.get_mut(&connection) {
            stream.frames.offer(frame);
        }
    }

    pub fn received(&self, connection: u64) -> Vec<ReceivedSurface> {
        self.streams
            .get(&connection)
            .and_then(|stream| stream.received(connection))
            .into_iter()
            .collect()
    }

    pub fn pending(&self) -> bool {
        self.streams
            .values()
            .any(|stream| stream.frames.has_pending())
            || self.videos.values().any(VideoSurface::pending)
    }

    pub fn open_video(
        &mut self,
        id: u64,
        source: VideoSource,
        sink: VideoSink,
    ) -> Result<(), Box<dyn Error>> {
        self.videos.remove(&id);
        let video = VideoSurface::spawn(id, source, sink, self.wake.clone())?;
        self.videos.insert(id, video);
        Ok(())
    }

    pub fn control_video(&self, id: u64, control: VideoControl) {
        if let Some(video) = self.videos.get(&id) {
            video.control(control);
        }
    }

    pub fn close_video(&mut self, id: u64) {
        self.videos.remove(&id);
    }

    pub fn place(&mut self, layers: &[SurfaceLayer]) {
        self.layers = layers.to_vec();
    }

    pub fn layers(&self) -> &[SurfaceLayer] {
        &self.layers
    }

    /// Before a composite: takes ownership of each newest frame and hands the
    /// producer back every older one.
    pub fn latch(&mut self, gpu: &Gpu) -> Result<(), vk::Result> {
        for video in self.videos.values_mut() {
            if let Err(error) = video.upload(gpu) {
                tracing::warn!(%error, "polymer: could not upload a shell video frame");
            }
        }
        let Some(family) = self.vulkan.as_ref().map(|vulkan| vulkan.family) else {
            return Ok(());
        };
        let mut barriers = Vec::new();
        let mut releases = Vec::new();
        for (&connection, stream) in self.streams.iter_mut() {
            if let Some(value) = stream.latch(&mut barriers, family) {
                releases.push((connection, value));
            }
        }
        let signals = releases
            .iter()
            .filter_map(|(connection, _)| self.streams[connection].ring.release_semaphore())
            .map(|semaphore| (semaphore, 0))
            .collect::<Vec<_>>();
        self.submit(&barriers, &signals)?;
        releases
            .into_iter()
            .try_for_each(|(connection, value)| self.streams[&connection].ring.released(value))
    }

    fn submit(
        &self,
        barriers: &[vk::ImageMemoryBarrier<'_>],
        signals: &[(vk::Semaphore, u64)],
    ) -> Result<(), vk::Result> {
        let Some(vulkan) = self
            .vulkan
            .as_ref()
            .filter(|_| !barriers.is_empty() || !signals.is_empty())
        else {
            return Ok(());
        };
        let (semaphores, values): (Vec<_>, Vec<_>) = signals.iter().copied().unzip();
        let commands = [self.command];
        let mut timeline =
            vk::TimelineSemaphoreSubmitInfo::default().signal_semaphore_values(&values);
        let device = &vulkan.device;
        unsafe {
            device.wait_for_fences(&[self.fence], true, u64::MAX)?;
            device.reset_fences(&[self.fence])?;
            device.begin_command_buffer(
                self.command,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            device.cmd_pipeline_barrier(
                self.command,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                barriers,
            );
            device.end_command_buffer(self.command)?;
            device.queue_submit(
                vulkan.queue,
                &[vk::SubmitInfo::default()
                    .command_buffers(&commands)
                    .signal_semaphores(&semaphores)
                    .push_next(&mut timeline)],
                self.fence,
            )
        }
    }

    /// The image a composite draws for `connection`, and the texture
    /// coordinates of the destination's corners, clockwise from top left.
    pub fn quad(&self, layer: &SurfaceLayer) -> Option<(&wgpu::BindGroup, [[f32; 2]; 4])> {
        let (bind, turns) = match self.streams.get(&layer.connection) {
            Some(stream) => (
                stream.binds.get(stream.held? as usize)?,
                stream.quarter_turns,
            ),
            None => (self.videos.get(&layer.connection)?.bind()?, 0),
        };
        let [left, top, right, bottom] = layer.placement.source;
        let raw = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        let turns = usize::from(turns % 4);
        let corner = |[x, y]: [f32; 2]| {
            let edge = |from: [f32; 2], to: [f32; 2]| {
                [
                    from[0] + (to[0] - from[0]) * x,
                    from[1] + (to[1] - from[1]) * x,
                ]
            };
            let upper = edge(raw[turns], raw[(turns + 1) % 4]);
            let lower = edge(raw[(turns + 3) % 4], raw[(turns + 2) % 4]);
            [
                upper[0] + (lower[0] - upper[0]) * y,
                upper[1] + (lower[1] - upper[1]) * y,
            ]
        };
        Some((
            bind,
            [
                corner([left, top]),
                corner([right, top]),
                corner([right, bottom]),
                corner([left, bottom]),
            ],
        ))
    }
}

impl Drop for Surfaces {
    fn drop(&mut self) {
        self.clear();
        if let Some(vulkan) = &self.vulkan {
            unsafe {
                let _ = vulkan.device.wait_for_fences(&[self.fence], true, u64::MAX);
                vulkan.device.destroy_fence(self.fence, None);
                vulkan.device.destroy_command_pool(self.pool, None);
            }
        }
    }
}
