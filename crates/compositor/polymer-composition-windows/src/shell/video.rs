use crate::surfaces::VideoFrames;
use polymer_composition::VideoImages;
use polymer_shader::FrameBlit;
use std::collections::HashMap;
use std::sync::Arc;
use vello::peniko::ImageData;
use vello::wgpu;
use windows::core::{IUnknown, Interface};

struct VideoTarget {
    image: ImageData,
    frames: Arc<VideoFrames>,
    slots: Vec<wgpu::Texture>,
    texture: wgpu::Texture,
    copied: Option<u64>,
}

impl VideoTarget {
    fn new(device: &wgpu::Device, image: &ImageData, frames: Arc<VideoFrames>) -> Self {
        let size = wgpu::Extent3d {
            width: frames.width,
            height: frames.height,
            depth_or_array_layers: 1,
        };
        let slots = frames
            .stream
            .resources()
            .iter()
            .map(|resource| {
                // SAFETY: the frame ring's resources were opened on this device, and the
                // video session keeps them alive while `frames` is shared.
                unsafe {
                    let texture = wgpu_hal::dx12::Device::texture_from_raw(
                        resource.clone(),
                        wgpu::TextureFormat::Bgra8Unorm,
                        wgpu::TextureDimension::D2,
                        size,
                        1,
                        1,
                    );
                    device.create_texture_from_hal::<wgpu_hal::api::Dx12>(
                        texture,
                        &wgpu::TextureDescriptor {
                            label: Some("polymer video frame"),
                            size,
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                            format: wgpu::TextureFormat::Bgra8Unorm,
                            usage: wgpu::TextureUsages::TEXTURE_BINDING,
                            view_formats: &[],
                        },
                        wgpu::TextureUses::PRESENT,
                    )
                }
            })
            .collect();
        let texture = FrameBlit::output(device, frames.width, frames.height);
        Self {
            image: image.clone(),
            frames,
            slots,
            texture,
            copied: None,
        }
    }
}

/// The latest frames of the videos that shell placeholders show, copied out of
/// each video's frame ring so its decoder can reuse the slot.
#[derive(Default)]
pub(super) struct VideoTextures {
    targets: HashMap<u64, VideoTarget>,
    blit: FrameBlit,
}

impl VideoTextures {
    /// Copies the newest frame of the video `image` shows, returning the texture
    /// holding it when it changed.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        image: &ImageData,
    ) -> Option<wgpu::Texture> {
        let id = image.data.id();
        let frames = VideoFrames::get(VideoImages::video(image)?)?;
        // SAFETY: the raw device is only compared by identity.
        let identity = unsafe { device.as_hal::<wgpu_hal::api::Dx12>() }
            .and_then(|hal| hal.raw_device().cast::<IUnknown>().ok())
            .map(|device| device.as_raw() as usize);
        if identity != Some(frames.device) {
            return None;
        }
        if !self
            .targets
            .get(&id)
            .is_some_and(|target| Arc::ptr_eq(&target.frames, &frames))
        {
            self.targets
                .insert(id, VideoTarget::new(device, image, frames));
        }
        let target = self.targets.get(&id)?;
        let ready = target.frames.latest()?;
        if target.copied == Some(ready.frame_number) {
            return None;
        }
        let slot = target.slots.get(ready.slot as usize)?.clone();
        let mut encoder = device.create_command_encoder(&Default::default());
        self.blit
            .record(device, &mut encoder, &slot, &target.texture);
        encoder.transition_resources(
            std::iter::empty(),
            std::iter::once(wgpu::TextureTransition {
                texture: &slot,
                selector: None,
                state: wgpu::TextureUses::PRESENT,
            }),
        );
        queue.submit([encoder.finish()]);
        let target = self.targets.get_mut(&id)?;
        // SAFETY: the raw queue is only used to signal the ring's release fence after
        // the submission that read the slot.
        if let Some(hal) = unsafe { queue.as_hal::<wgpu_hal::api::Dx12>() }
            && let Err(error) = target
                .frames
                .stream
                .signal_release(hal.as_raw(), ready.sync_value)
        {
            tracing::warn!(%error, "polymer: releasing a video frame failed");
        }
        target.copied = Some(ready.frame_number);
        Some(target.texture.clone())
    }

    /// The texture holding the frame last copied for `image`.
    pub fn texture(&self, image: &ImageData) -> Option<wgpu::Texture> {
        self.targets
            .get(&image.data.id())
            .map(|target| target.texture.clone())
    }

    pub fn contains(&self, image: &ImageData) -> bool {
        self.targets.contains_key(&image.data.id())
    }

    /// Whether the video `image` shows has a frame that was not copied yet.
    pub fn is_animated(&self, image: &ImageData) -> bool {
        let frames = VideoImages::video(image).and_then(VideoFrames::get);
        frames.is_some_and(|frames| {
            self.targets.get(&image.data.id()).is_none_or(|target| {
                !Arc::ptr_eq(&frames, &target.frames)
                    || frames.latest().map(|ready| ready.frame_number) != target.copied
            })
        })
    }

    /// Forgets the videos whose placeholders were released, returning the
    /// images whose texture overrides must be removed.
    pub fn release_stale(&mut self) -> Vec<ImageData> {
        let stale: Vec<u64> = self
            .targets
            .iter()
            .filter(|(_, target)| VideoImages::video(&target.image).is_none())
            .map(|(id, _)| *id)
            .collect();
        stale
            .into_iter()
            .filter_map(|id| self.targets.remove(&id))
            .map(|target| target.image)
            .collect()
    }
}
