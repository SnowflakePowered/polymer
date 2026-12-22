use crate::{gpu::Gpu, video::VideoTextures};
use anyrender::PaintScene;
use anyrender_vello::VelloScenePainter;
use polymer_banner::BannerTextures;
use polymer_composition::{CompositionScene, RasterChunkId, VideoImages};
use polymer_mipmap::MipTextures;
use polymer_renderer::Extent;
use std::{collections::HashMap, error::Error};
use vello::{
    AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, peniko::ImageData, wgpu,
};

pub(crate) struct Rasterizer {
    renderer: Renderer,
    banners: BannerTextures,
    mips: MipTextures,
    videos: VideoTextures,
}

/// One rasterized chunk, stored with straight alpha.
pub(crate) struct RasterLayer {
    pub bind: wgpu::BindGroup,
    pub extent: Extent,
    _texture: wgpu::Texture,
    scene: anyrender::Scene,
    videos: Vec<ImageData>,
}

impl Rasterizer {
    pub fn new(gpu: &Gpu) -> Result<Self, Box<dyn Error>> {
        let renderer = Renderer::new(
            &gpu.device,
            RendererOptions {
                use_cpu: false,
                antialiasing_support: AaSupport::area_only(),
                num_init_threads: None,
                pipeline_cache: None,
            },
        )?;
        Ok(Self {
            renderer,
            banners: BannerTextures::default(),
            mips: MipTextures::default(),
            videos: VideoTextures::default(),
        })
    }

    /// Rasterizes every chunk whose scene or extent changed, and drops chunks
    /// the scene no longer contains.
    pub fn render(
        &mut self,
        gpu: &Gpu,
        scene: &CompositionScene,
        layers: &mut HashMap<RasterChunkId, RasterLayer>,
    ) -> Result<(), Box<dyn Error>> {
        for image in self.mips.begin_frame(scene.mip_generation) {
            self.renderer.override_image(&image, None);
        }
        for chunk in &scene.raster_chunks {
            let extent = Extent::new(
                chunk.bounds.width().ceil().max(1.0) as u32,
                chunk.bounds.height().ceil().max(1.0) as u32,
            );
            let unchanged = layers.get(&chunk.id).is_some_and(|layer| {
                layer.extent == extent
                    && layer.scene == chunk.scene
                    && !layer
                        .videos
                        .iter()
                        .any(|image| self.videos.is_animated(image))
            });
            if !unchanged {
                let layer = self.rasterize(gpu, &chunk.scene, extent)?;
                layers.insert(chunk.id, layer);
            }
        }
        for image in self
            .banners
            .release_stale()
            .into_iter()
            .chain(self.mips.release_stale())
            .chain(self.videos.release_stale())
        {
            self.renderer.override_image(&image, None);
        }
        layers.retain(|id, _| scene.raster_chunks.iter().any(|chunk| chunk.id == *id));
        Ok(())
    }

    fn rasterize(
        &mut self,
        gpu: &Gpu,
        scene: &anyrender::Scene,
        extent: Extent,
    ) -> Result<RasterLayer, Box<dyn Error>> {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Polymer shell fragment"),
            size: wgpu::Extent3d {
                width: extent.width,
                height: extent.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let mut encoded = vello::Scene::new();
        VelloScenePainter::new(&mut encoded).append_scene(scene.clone(), kurbo::Affine::IDENTITY);
        let videos = self.override_images(gpu, &encoded);
        self.renderer.render_to_texture(
            &gpu.device,
            &gpu.queue,
            &encoded,
            &texture.create_view(&Default::default()),
            &RenderParams {
                base_color: vello::peniko::Color::TRANSPARENT,
                width: extent.width,
                height: extent.height,
                antialiasing_method: AaConfig::Area,
            },
        )?;
        Ok(RasterLayer {
            bind: gpu.bind(&texture, &gpu.nearest),
            extent,
            _texture: texture,
            scene: scene.clone(),
            videos,
        })
    }

    /// Points each image the scene draws at its texture, returning the
    /// videos among them.
    fn override_images(&mut self, gpu: &Gpu, scene: &vello::Scene) -> Vec<ImageData> {
        let mut videos = Vec::new();
        for patch in &scene.encoding().resources.patches {
            let vello_encoding::Patch::Image { image, .. } = patch else {
                continue;
            };
            if VideoImages::video(image).is_some() {
                videos.push(image.clone());
            }
            if let Some(texture) = self
                .videos
                .prepare(gpu, image)
                .or_else(|| self.banners.prepare(&gpu.device, &gpu.queue, image))
                .or_else(|| self.mips.prepare(&gpu.device, &gpu.queue, image))
            {
                self.renderer.override_image(
                    image,
                    Some(wgpu::TexelCopyTextureInfoBase {
                        texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    }),
                );
            }
            self.renderer.mark_override_image_dirty(image);
        }
        videos
    }
}
