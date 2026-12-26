use crate::{gpu::Gpu, video::VideoTextures};
use anyrender::PaintScene;
use anyrender_vello::VelloScenePainter;
use polymer_banner::BannerTextures;
use polymer_composition::{CompositionScene, RasterChunkId, VideoImages};
use polymer_mipmap::MipTextures;
use polymer_renderer::Extent;
use polymer_shader::ShaderTextures;
use std::{collections::HashMap, error::Error};
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, wgpu};

pub(crate) struct Rasterizer {
    renderer: Renderer,
    banners: BannerTextures,
    mips: MipTextures,
    effects: ShaderTextures,
    videos: VideoTextures,
    captures: HashMap<u64, anyrender::Scene>,
}

/// One rasterized chunk, stored with straight alpha.
pub(crate) struct RasterLayer {
    pub bind: wgpu::BindGroup,
    pub extent: Extent,
    _texture: wgpu::Texture,
    scene: std::sync::Arc<anyrender::Scene>,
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
            effects: ShaderTextures::default(),
            videos: VideoTextures::default(),
            captures: HashMap::new(),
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
        self.effects.begin_frame();
        self.render_captures(gpu, scene)?;
        for chunk in &scene.raster_chunks {
            let extent = Extent::new(
                chunk.bounds.width().ceil().max(1.0) as u32,
                chunk.bounds.height().ceil().max(1.0) as u32,
            );
            let unchanged = layers
                .get(&chunk.id)
                .is_some_and(|layer| layer.extent == extent && layer.scene == chunk.scene)
                && !self.animates(&chunk.scene);
            if !unchanged {
                let layer =
                    self.rasterize(gpu, &chunk.scene, extent, chunk.projection.is_some())?;
                layers.insert(chunk.id, layer);
            }
        }
        for image in self
            .banners
            .release_stale()
            .into_iter()
            .chain(self.mips.release_stale())
            .chain(self.effects.release_stale())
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
        scene: &std::sync::Arc<anyrender::Scene>,
        extent: Extent,
        projected: bool,
    ) -> Result<RasterLayer, Box<dyn Error>> {
        let texture = Self::target(gpu, extent.width, extent.height, "Polymer shell fragment");
        self.paint(gpu, scene, &texture)?;
        Ok(RasterLayer {
            bind: gpu.bind(&texture, if projected { &gpu.linear } else { &gpu.nearest }),
            extent,
            _texture: texture,
            scene: scene.clone(),
        })
    }

    /// Paints shell content captured for shader samplers into the textures
    /// those samplers read, before the chunks that draw the shaded elements.
    fn render_captures(
        &mut self,
        gpu: &Gpu,
        scene: &CompositionScene,
    ) -> Result<(), Box<dyn Error>> {
        for capture in &scene.captures {
            let current = self.effects.capture_texture(capture.key).filter(|texture| {
                (texture.width(), texture.height()) == (capture.width, capture.height)
            });
            if current.is_some()
                && self.captures.get(&capture.key) == Some(&capture.scene)
                && !self.animates(&capture.scene)
            {
                continue;
            }
            let texture = current.unwrap_or_else(|| {
                Self::target(gpu, capture.width, capture.height, "Polymer shell capture")
            });
            self.paint(gpu, &capture.scene, &texture)?;
            self.effects
                .capture(&gpu.device, &gpu.queue, capture.key, texture);
            self.captures.insert(capture.key, capture.scene.clone());
        }
        self.captures
            .retain(|key, _| scene.captures.iter().any(|capture| capture.key == *key));
        self.effects
            .retain_captures(|key| scene.captures.iter().any(|capture| capture.key == key));
        Ok(())
    }

    fn target(gpu: &Gpu, width: u32, height: u32, label: &str) -> wgpu::Texture {
        gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
    }

    fn paint(
        &mut self,
        gpu: &Gpu,
        scene: &anyrender::Scene,
        texture: &wgpu::Texture,
    ) -> Result<(), Box<dyn Error>> {
        let mut encoded = vello::Scene::new();
        VelloScenePainter::new(&mut encoded).append_scene(scene.clone(), kurbo::Affine::IDENTITY);
        self.override_images(gpu, &encoded);
        self.renderer.render_to_texture(
            &gpu.device,
            &gpu.queue,
            &encoded,
            &texture.create_view(&Default::default()),
            &RenderParams {
                base_color: vello::peniko::Color::TRANSPARENT,
                width: texture.width(),
                height: texture.height(),
                antialiasing_method: AaConfig::Area,
            },
        )?;
        Ok(())
    }

    /// Whether `scene` draws a video with a new frame or a shaded image whose
    /// inputs changed.
    fn animates(&self, scene: &anyrender::Scene) -> bool {
        scene.commands.iter().any(|command| match command {
            anyrender::recording::RenderCommand::Fill(fill) => match &fill.brush {
                anyrender::Paint::Image(brush) => {
                    self.videos.is_animated(&brush.image) || self.effects.is_animated(&brush.image)
                }
                _ => false,
            },
            _ => false,
        })
    }

    /// Points each image the scene draws at its texture, skipping video
    /// frames whose size no longer matches their placeholder.
    fn override_images(&mut self, gpu: &Gpu, scene: &vello::Scene) {
        for patch in &scene.encoding().resources.patches {
            let vello_encoding::Patch::Image { image, .. } = patch else {
                continue;
            };
            let base = self
                .videos
                .prepare(gpu, image)
                .or_else(|| self.banners.prepare(&gpu.device, &gpu.queue, image))
                .or_else(|| self.mips.prepare(&gpu.device, &gpu.queue, image));
            let (mips, videos) = (&self.mips, &self.videos);
            if let Some(texture) = self
                .effects
                .prepare(&gpu.device, &gpu.queue, image, base, || {
                    videos.texture(image).or_else(|| mips.texture(image))
                })
                .filter(|texture| {
                    VideoImages::video(image).is_none()
                        || (texture.width(), texture.height()) == (image.width, image.height)
                })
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
    }
}
