use super::frames::VideoFrames;
use super::reader::PixelBuffer;
use objc2::runtime::ProtocolObject;
use objc2_core_video::{CVPixelBufferGetHeight, CVPixelBufferGetIOSurface, CVPixelBufferGetWidth};
use objc2_metal::{
    MTLDevice, MTLPixelFormat, MTLStorageMode, MTLTextureDescriptor, MTLTextureType,
    MTLTextureUsage,
};
use polymer_composition::VideoImages;
use polymer_shader::FrameBlit;
use std::collections::HashMap;
use std::sync::Arc;
use vello::peniko::ImageData;
use vello::wgpu;

struct VideoTarget {
    image: ImageData,
    frames: Arc<VideoFrames>,
    texture: wgpu::Texture,
    copied: Option<u64>,
    held: [Option<Arc<PixelBuffer>>; 2],
}

/// The latest frames of the videos that shell placeholders show, copied out of
/// their IOSurfaces into textures Vello can sample.
#[derive(Default)]
pub(crate) struct VideoTextures {
    targets: HashMap<u64, VideoTarget>,
    blit: FrameBlit,
}

impl VideoTextures {
    fn source(
        device: &wgpu::Device,
        native: &ProtocolObject<dyn MTLDevice>,
        buffer: &PixelBuffer,
        size: wgpu::Extent3d,
    ) -> Option<wgpu::Texture> {
        let surface = CVPixelBufferGetIOSurface(Some(&buffer.0))?;
        // SAFETY: the descriptor describes the pixel buffer's single BGRA plane.
        let descriptor = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::BGRA8Unorm,
                size.width as usize,
                size.height as usize,
                false,
            )
        };
        descriptor.setStorageMode(MTLStorageMode::Shared);
        descriptor.setUsage(MTLTextureUsage::ShaderRead);
        let raw = native.newTextureWithDescriptor_iosurface_plane(&descriptor, &surface, 0)?;
        // SAFETY: the texture was made on wgpu's own Metal device with `size`, and
        // holds the decoded frame.
        unsafe {
            let texture = wgpu_hal::metal::Device::texture_from_raw(
                raw,
                wgpu::TextureFormat::Bgra8Unorm,
                MTLTextureType::Type2D,
                1,
                1,
                wgpu_hal::CopyExtent {
                    width: size.width,
                    height: size.height,
                    depth: 1,
                },
                None,
            );
            Some(device.create_texture_from_hal::<wgpu_hal::api::Metal>(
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
                wgpu::TextureUses::UNINITIALIZED,
            ))
        }
    }

    /// Copies the newest frame of the video `image` shows, returning the texture
    /// holding it when it changed.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        native: &ProtocolObject<dyn MTLDevice>,
        image: &ImageData,
    ) -> Option<wgpu::Texture> {
        let id = image.data.id();
        let frames = VideoFrames::get(VideoImages::video(image)?)?;
        let (number, buffer) = frames.latest()?;
        let size = wgpu::Extent3d {
            width: CVPixelBufferGetWidth(&buffer.0) as u32,
            height: CVPixelBufferGetHeight(&buffer.0) as u32,
            depth_or_array_layers: 1,
        };
        if !self.targets.get(&id).is_some_and(|target| {
            Arc::ptr_eq(&target.frames, &frames) && target.texture.size() == size
        }) {
            let target = VideoTarget {
                image: image.clone(),
                frames,
                texture: FrameBlit::output(device, size.width, size.height),
                copied: None,
                held: [None, None],
            };
            self.targets.insert(id, target);
        }
        let target = self.targets.get_mut(&id)?;
        if target.copied == Some(number) {
            return None;
        }
        let source = Self::source(device, native, &buffer, size)?;
        let mut encoder = device.create_command_encoder(&Default::default());
        self.blit
            .record(device, &mut encoder, &source, &target.texture);
        queue.submit([encoder.finish()]);
        target.held.swap(0, 1);
        target.held[0] = Some(buffer);
        target.copied = Some(number);
        Some(target.texture.clone())
    }

    /// The texture holding the frame last copied for `image`.
    pub fn texture(&self, image: &ImageData) -> Option<wgpu::Texture> {
        self.targets
            .get(&image.data.id())
            .map(|target| target.texture.clone())
    }

    /// Whether the video `image` shows has a frame that was not copied yet.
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
