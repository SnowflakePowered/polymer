use super::frames::VideoFrames;
use crate::gpu::Gpu;
use gstreamer as gst;
use gstreamer_video::prelude::*;
use polymer_composition::VideoImages;
use std::{
    collections::{HashMap, HashSet},
    error::Error,
};
use vello::{peniko::ImageData, wgpu};

/// The newest frame of each open video, uploaded for the shell rasterizer to
/// draw in place of the video's placeholder image.
#[derive(Default)]
pub(crate) struct VideoTextures {
    textures: HashMap<u64, wgpu::Texture>,
}

impl VideoTextures {
    /// Uploads every frame decoded since the last call, returning the videos
    /// whose picture changed.
    pub fn update(&mut self, gpu: &Gpu) -> HashSet<u64> {
        self.textures.retain(|id, _| VideoFrames::is_open(*id));
        VideoFrames::take_all()
            .into_iter()
            .filter_map(|(id, sample)| match self.upload(gpu, id, &sample) {
                Ok(()) => Some(id),
                Err(error) => {
                    tracing::warn!(%error, "polymer: could not upload a shell video frame");
                    None
                }
            })
            .collect()
    }

    pub fn texture(&self, image: &ImageData) -> Option<wgpu::Texture> {
        VideoImages::video(image).and_then(|id| self.textures.get(&id).cloned())
    }

    fn upload(&mut self, gpu: &Gpu, id: u64, sample: &gst::Sample) -> Result<(), Box<dyn Error>> {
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
        let texture = self
            .textures
            .entry(id)
            .and_modify(|texture| {
                if texture.size() != size {
                    *texture = Self::create(gpu, size);
                }
            })
            .or_insert_with(|| Self::create(gpu, size));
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

    fn create(gpu: &Gpu, size: wgpu::Extent3d) -> wgpu::Texture {
        gpu.device.create_texture(&wgpu::TextureDescriptor {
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
        })
    }
}
