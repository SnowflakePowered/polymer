mod presenter;
mod stream;

use crate::gpu::{Commands, Gpu, Vulkan};
use crate::video::{VideoSurface, Wake};
use ash::vk;
use polymer_composition::{ShaderContent, SurfaceLayer, VideoControl, VideoSink, VideoSource};
use polymer_consumer_vulkan::ImportedImageRing;
use polymer_protocol::FrameReady;
use polymer_renderer::ReceivedSurface;
use polymer_renderer::renderer::frame_ownership::SurfaceFrames;
use polymer_surface::{RgbaScreenshot, SurfaceOffer};
use presenter::Presenter;
use std::{
    collections::{HashMap, VecDeque},
    error::Error,
};
use stream::Stream;
use vello::wgpu;

/// Captured streams imported into the compositor's device. Each holds the
/// slot it last drew until a newer frame replaces it.
pub(crate) struct Surfaces {
    streams: HashMap<u64, Stream>,
    videos: HashMap<u64, VideoSurface>,
    wake: Wake,
    layers: Vec<SurfaceLayer>,
    presenters: HashMap<u64, Presenter>,
    groups: HashMap<u64, u64>,
    contents: VecDeque<ShaderContent>,
    vulkan: Option<Vulkan>,
    commands: Option<Commands>,
}

impl Surfaces {
    pub fn new(gpu: &Gpu, wake: Wake) -> Result<Self, vk::Result> {
        let vulkan = gpu.capture.then(|| gpu.vulkan()).flatten();
        let commands = vulkan
            .as_ref()
            .map(|vulkan| Commands::new(vulkan, 1))
            .transpose()?;
        Ok(Self {
            streams: HashMap::new(),
            videos: HashMap::new(),
            wake,
            layers: Vec::new(),
            presenters: HashMap::new(),
            groups: HashMap::new(),
            contents: VecDeque::new(),
            vulkan,
            commands,
        })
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
        group: Option<u64>,
    ) -> Result<Option<u64>, Box<dyn Error>> {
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
            .map(|&image| {
                gpu.wrap(
                    image,
                    ring.format,
                    (ring.width, ring.height),
                    (
                        wgpu::TextureUsages::TEXTURE_BINDING,
                        wgpu::TextureUses::RESOURCE,
                    ),
                    Box::new(|| {}),
                )
            })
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
                fresh: false,
            },
        );
        if let Some(group) = group {
            self.groups.insert(offer.connection_id(), group);
        }
        Ok(group)
    }

    pub fn remove(&mut self, connection: u64) {
        self.presenters.remove(&connection);
        if let Some(group) = self.groups.remove(&connection)
            && !self.groups.values().any(|&other| other == group)
        {
            self.presenters.remove(&group);
        }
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
            || self.presenters.values().any(Presenter::pending)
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
        &mut self,
        barriers: &[vk::ImageMemoryBarrier<'_>],
        signals: &[(vk::Semaphore, u64)],
    ) -> Result<(), vk::Result> {
        let (Some(vulkan), Some(commands)) = (&self.vulkan, &mut self.commands) else {
            return Ok(());
        };
        if barriers.is_empty() && signals.is_empty() {
            return Ok(());
        }
        let command = commands.begin()?;
        unsafe {
            vulkan.device.cmd_pipeline_barrier(
                command,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                barriers,
            );
        }
        commands.submit(signals)
    }

    /// Reads back the frame a stream currently shows, upright.
    pub fn snapshot(&mut self, connection: u64) -> Result<Option<RgbaScreenshot>, Box<dyn Error>> {
        let (Some(stream), Some(vulkan), Some(commands)) = (
            self.streams.get(&connection),
            &self.vulkan,
            &mut self.commands,
        ) else {
            return Ok(None);
        };
        let Some(image) = stream.held.and_then(|slot| stream.ring.image(slot)) else {
            return Ok(None);
        };
        let format = stream.ring.format;
        if !matches!(
            format,
            vk::Format::B8G8R8A8_UNORM
                | vk::Format::R8G8B8A8_UNORM
                | vk::Format::A2B10G10R10_UNORM_PACK32
        ) {
            return Err(format!("cannot read back {format:?} frames").into());
        }
        let extent = (stream.ring.width, stream.ring.height);
        let mut pixels = vulkan.copy_image(
            commands,
            image,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            extent,
            None,
        )?;
        for pixel in pixels.as_chunks_mut::<4>().0 {
            match format {
                vk::Format::B8G8R8A8_UNORM => pixel.swap(0, 2),
                vk::Format::A2B10G10R10_UNORM_PACK32 => {
                    let packed = u32::from_le_bytes(*pixel);
                    let channel = |shift: u32| (packed >> (shift + 2) & 0xff) as u8;
                    *pixel = [channel(0), channel(10), channel(20), 0];
                }
                _ => {}
            }
            pixel[3] = 255;
        }
        let (width, height, pixels) = polymer_renderer::renderer::normalize_rgba(
            extent.0,
            extent.1,
            &pixels,
            false,
            stream.quarter_turns,
        );
        Ok(Some(RgbaScreenshot {
            width,
            height,
            pixels,
        }))
    }
}

impl Drop for Surfaces {
    fn drop(&mut self) {
        self.clear();
    }
}
