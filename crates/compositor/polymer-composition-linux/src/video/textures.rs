use super::frames::VideoFrames;
use crate::gpu::Gpu;
use gstreamer as gst;
use gstreamer_video::prelude::*;
use polymer_composition::VideoImages;
use std::{collections::HashMap, error::Error, sync::Arc};
use vello::{peniko::ImageData, wgpu};

struct VideoTarget {
    image: ImageData,
    frames: Arc<VideoFrames>,
    texture: Option<wgpu::Texture>,
    copied: Option<u64>,
}

/// The latest frames of the videos that shell placeholders show, uploaded for
/// the rasterizer to draw in place of each placeholder.
#[derive(Default)]
pub(crate) struct VideoTextures {
    targets: HashMap<u64, VideoTarget>,
}

impl VideoTextures {
    /// Uploads the newest frame of the video `image` shows, returning the
    /// texture holding it when it changed.
    pub fn prepare(&mut self, gpu: &Gpu, image: &ImageData) -> Option<wgpu::Texture> {
        let frames = VideoFrames::get(VideoImages::video(image)?)?;
        let id = image.data.id();
        if !self
            .targets
            .get(&id)
            .is_some_and(|target| Arc::ptr_eq(&target.frames, &frames))
        {
            self.targets.insert(
                id,
                VideoTarget {
                    image: image.clone(),
                    frames,
                    texture: None,
                    copied: None,
                },
            );
        }
        let target = self.targets.get_mut(&id)?;
        let (number, sample) = target.frames.latest()?;
        if target.copied == Some(number) {
            return None;
        }
        target.copied = Some(number);
        if let Err(error) = target.upload(gpu, &sample) {
            tracing::warn!(%error, "polymer: could not upload a shell video frame");
            return None;
        }
        target.texture.clone()
    }

    /// The texture holding the frame last uploaded for `image`.
    pub fn texture(&self, image: &ImageData) -> Option<wgpu::Texture> {
        self.targets
            .get(&image.data.id())
            .and_then(|target| target.texture.clone())
    }

    /// Whether the video `image` shows has a frame that was not uploaded yet.
    pub fn is_animated(&self, image: &ImageData) -> bool {
        let frames = VideoImages::video(image).and_then(VideoFrames::get);
        frames.is_some_and(|frames| {
            self.targets.get(&image.data.id()).is_none_or(|target| {
                !Arc::ptr_eq(&frames, &target.frames)
                    || frames.latest().map(|(number, _)| number) != target.copied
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

impl VideoTarget {
    fn upload(&mut self, gpu: &Gpu, sample: &gst::Sample) -> Result<(), Box<dyn Error>> {
        let caps = sample.caps().ok_or("the frame carried no format")?;
        let info = gstreamer_video::VideoInfo::from_caps(caps)?;
        let buffer = sample.buffer_owned().ok_or("the frame carried no image")?;
        let frame = gstreamer_video::VideoFrame::from_buffer_readable(buffer, &info)
            .map_err(|_| "the frame could not be mapped")?;
        let size = wgpu::Extent3d {
            width: info.width(),
            height: info.height(),
            depth_or_array_layers: 1,
        };
        let texture = match &self.texture {
            Some(texture) if texture.size() == size => texture.clone(),
            _ => {
                let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("polymer shell video"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::COPY_DST
                        | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                self.texture = Some(texture.clone());
                texture
            }
        };
        gpu.queue.write_texture(
            texture.as_image_copy(),
            frame.plane_data(0)?,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(u32::try_from(frame.plane_stride()[0])?),
                rows_per_image: Some(info.height()),
            },
            size,
        );
        Ok(())
    }
}
