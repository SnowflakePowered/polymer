use crate::overlay::{Overlay, OverlayPainter};
use anyrender::{AntiAliasing, PaintScene};
use anyrender_vello::VelloScenePainter;
use kurbo::Affine;
use ndk::native_window::NativeWindow;
use polymer_banner::BannerTextures;
use polymer_mipmap::MipTextures;
use polymer_composition::{
    CompositionScene, ShellCompositionGroup, ShellRasterChunk, SurfaceLayer, window_of,
};
use std::error::Error;
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, wgpu};
use winit::raw_window_handle::{AndroidDisplayHandle, HasWindowHandle, RawDisplayHandle};

pub(crate) struct Device {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    banners: BannerTextures,
    mips: MipTextures,
}

impl Device {
    pub(crate) async fn new() -> Result<Self, Box<dyn Error>> {
        let mut options = wgpu::InstanceDescriptor::new_without_display_handle();
        options.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(options);
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions::default())
            .await?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await?;
        let renderer = Renderer::new(
            &device,
            RendererOptions {
                use_cpu: false,
                antialiasing_support: AaSupport::area_only(),
                num_init_threads: None,
                pipeline_cache: None,
            },
        )?;
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            renderer,
            banners: BannerTextures::default(),
            mips: MipTextures::default(),
        })
    }

    /// Draws the banners, models and mipmapped images `scene` places, and points each one's
    /// placeholder at its texture.
    fn draw_banners(&mut self, scene: &vello::Scene) {
        for patch in &scene.encoding().resources.patches {
            let vello_encoding::Patch::Image { image, .. } = patch else {
                continue;
            };
            let prepared = self
                .banners
                .prepare(&self.device, &self.queue, image)
                .or_else(|| self.mips.prepare(&self.device, &self.queue, image));
            if let Some(texture) = prepared {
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
            if self.banners.is_rendered(image) || self.mips.texture(image).is_some() {
                self.renderer.mark_override_image_dirty(image);
            }
        }
    }
}

/// One entry of a group's paint order.
enum Item<'a> {
    Chunk(&'a ShellRasterChunk),
    Group(&'a ShellCompositionGroup),
    Surface(&'a SurfaceLayer),
}

pub(crate) struct Presenter {
    surface: Option<wgpu::Surface<'static>>,
    config: wgpu::SurfaceConfiguration,
    gpu: Device,
    blitter: wgpu::util::TextureBlitter,
    overlay: OverlayPainter,
    target: Option<(wgpu::Texture, wgpu::TextureView)>,
}

impl Presenter {
    /// # Safety
    /// `window` must outlive the presenter.
    pub(crate) unsafe fn new(gpu: Device, window: &NativeWindow) -> Result<Self, Box<dyn Error>> {
        let surface = unsafe { Self::create_surface(&gpu, window)? };
        let mut config = surface
            .get_default_config(
                &gpu.adapter,
                window.width().max(1) as u32,
                window.height().max(1) as u32,
            )
            .ok_or("the window surface is not supported by the adapter")?;
        config.format = config.format.remove_srgb_suffix();
        config.usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let alpha_modes = surface.get_capabilities(&gpu.adapter).alpha_modes;
        if let Some(mode) = [
            wgpu::CompositeAlphaMode::PreMultiplied,
            wgpu::CompositeAlphaMode::Inherit,
        ]
        .into_iter()
        .find(|mode| alpha_modes.contains(mode))
        {
            config.alpha_mode = mode;
        }
        surface.configure(&gpu.device, &config);
        // Vello writes straight alpha; the window composes premultiplied.
        let blitter = wgpu::util::TextureBlitterBuilder::new(&gpu.device, config.format)
            .blend_state(wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::SrcAlpha,
                    dst_factor: wgpu::BlendFactor::Zero,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent::REPLACE,
            })
            .build();
        let overlay = OverlayPainter::new(&gpu.device, config.format);
        Ok(Self {
            surface: Some(surface),
            config,
            gpu,
            blitter,
            overlay,
            target: None,
        })
    }

    /// # Safety
    /// `window` must outlive the surface.
    unsafe fn create_surface(
        gpu: &Device,
        window: &NativeWindow,
    ) -> Result<wgpu::Surface<'static>, Box<dyn Error>> {
        Ok(unsafe {
            gpu.instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: Some(
                        RawDisplayHandle::Android(AndroidDisplayHandle::new()),
                    ),
                    raw_window_handle: window.window_handle()?.as_raw(),
                })?
        })
    }

    /// Releases the surface before its native window is destroyed.
    pub(crate) fn suspend(&mut self) {
        self.surface = None;
    }

    /// # Safety
    /// `window` must outlive the presenter.
    pub(crate) unsafe fn resume(&mut self, window: &NativeWindow) -> Result<(), Box<dyn Error>> {
        let surface = unsafe { Self::create_surface(&self.gpu, window)? };
        surface.configure(&self.gpu.device, &self.config);
        self.surface = Some(surface);
        Ok(())
    }

    /// Runs `overlay`'s egui and uploads its textures. Returns whether its appearance changed.
    pub(crate) fn update_overlay(
        &self,
        overlay: &mut Overlay,
        window: &winit::window::Window,
    ) -> bool {
        overlay.update(&self.overlay, &self.gpu.device, &self.gpu.queue, window)
    }

    /// Paints `scene` and then `overlay`, leaving each of `surfaces` transparent where
    /// it shows through from beneath the window, except for content above it.
    pub(crate) fn present(
        &mut self,
        scene: &CompositionScene,
        surfaces: &[SurfaceLayer],
        overlay: Option<&Overlay>,
    ) -> Result<(), Box<dyn Error>> {
        let Some(surface) = &self.surface else {
            return Ok(());
        };
        let (width, height) = (scene.width.max(1), scene.height.max(1));
        if (self.config.width, self.config.height) != (width, height) {
            self.config.width = width;
            self.config.height = height;
            surface.configure(&self.gpu.device, &self.config);
        }
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                surface.configure(&self.gpu.device, &self.config);
                return Ok(());
            }
            _ => return Ok(()),
        };
        if self
            .target
            .as_ref()
            .is_none_or(|(texture, _)| (texture.width(), texture.height()) != (width, height))
        {
            let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Polymer shell"),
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
            });
            let view = texture.create_view(&Default::default());
            self.target = Some((texture, view));
        }
        let Some((_, target)) = &self.target else {
            return Ok(());
        };
        for image in self.gpu.mips.begin_frame(scene.mip_generation) {
            self.gpu.renderer.override_image(&image, None);
        }
        let mut encoded = vello::Scene::new();
        let mut painter = VelloScenePainter::new(&mut encoded);
        for segment in 0.. {
            let mut seen = Vec::new();
            Self::paint(&mut painter, scene, surfaces, None, segment, &mut seen);
            let Some(surface) = seen.get(segment) else {
                break;
            };
            Self::clear(&mut painter, surface);
        }
        drop(painter);
        self.gpu.draw_banners(&encoded);
        self.gpu.renderer.render_to_texture(
            &self.gpu.device,
            &self.gpu.queue,
            &encoded,
            target,
            &RenderParams {
                base_color: vello::peniko::Color::TRANSPARENT,
                width,
                height,
                antialiasing_method: AaConfig::Area,
            },
        )?;
        let released = self.gpu.banners.release_stale();
        for image in released.into_iter().chain(self.gpu.mips.release_stale()) {
            self.gpu.renderer.override_image(&image, None);
        }
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        let view = frame.texture.create_view(&Default::default());
        self.blitter
            .copy(&self.gpu.device, &mut encoder, target, &view);
        if let Some(overlay) = overlay {
            self.overlay.draw(
                &self.gpu.device,
                &self.gpu.queue,
                &mut encoder,
                &view,
                (width, height),
                overlay,
            );
        }
        self.gpu.queue.submit([encoder.finish()]);
        self.gpu.queue.present(frame);
        Ok(())
    }

    /// Paints the content between the `segment`th surface in paint order and
    /// the next, recording the surfaces it passes in `seen`.
    fn paint<'a>(
        painter: &mut VelloScenePainter,
        scene: &'a CompositionScene,
        surfaces: &'a [SurfaceLayer],
        parent: Option<u64>,
        segment: usize,
        seen: &mut Vec<&'a SurfaceLayer>,
    ) {
        let chunks = scene
            .raster_chunks
            .iter()
            .filter(|chunk| chunk.group == parent && chunk.id.window() == 0)
            .map(|chunk| (chunk.z_order, Item::Chunk(chunk)));
        let groups = scene
            .composition_groups
            .iter()
            .filter(|group| group.parent == parent && window_of(group.id) == 0)
            .map(|group| (group.z_order, Item::Group(group)));
        let holes = surfaces
            .iter()
            .filter(|surface| surface.parent == parent)
            .map(|surface| (surface.z_order, Item::Surface(surface)));
        let mut items = chunks.chain(groups).chain(holes).collect::<Vec<_>>();
        items.sort_by_key(|(z_order, _)| *z_order);
        for (_, item) in items {
            match item {
                Item::Chunk(chunk) if seen.len() == segment => painter.append_scene(
                    chunk.scene.clone(),
                    Affine::translate((chunk.bounds.x0, chunk.bounds.y0)),
                ),
                Item::Chunk(_) => {}
                Item::Group(group) => {
                    painter.push_layer(
                        peniko::Fill::NonZero,
                        peniko::Mix::Normal,
                        group.opacity.clamp(0., 1.),
                        Affine::IDENTITY,
                        &group.bounds,
                        None,
                        None,
                    );
                    Self::paint(painter, scene, surfaces, Some(group.id), segment, seen);
                    painter.pop_layer();
                }
                Item::Surface(surface) => seen.push(surface),
            }
        }
    }

    /// Clears everything painted so far where `surface` shows through.
    fn clear(painter: &mut VelloScenePainter, surface: &SurfaceLayer) {
        let [left, top, right, bottom] = surface.placement.destination.map(f64::from);
        let hole = kurbo::Rect::new(left, top, right, bottom);
        painter.push_layer(
            peniko::Fill::NonZero,
            peniko::Compose::Clear,
            1.,
            Affine::IDENTITY,
            &hole,
            None,
            None,
        );
        painter.fill(
            peniko::Fill::NonZero,
            Affine::IDENTITY,
            peniko::Color::BLACK,
            None,
            &hole,
            AntiAliasing::Enabled,
        );
        painter.pop_layer();
    }
}
