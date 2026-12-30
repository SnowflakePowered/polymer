use crate::backdrop::{Backdrops, Beneath, REDUCTION};
use crate::batch::RasterBatch;
use crate::damage::{Cull, Damage};
use crate::layers::{Layers, Quad, Slot, Source, Step};
use crate::overlay::{Overlay, OverlayPainter};
use crate::video::Videos;
use anyrender::{AntiAliasing, PaintScene};
use anyrender_vello::VelloScenePainter;
use kurbo::{Affine, Shape};
use ndk::native_window::NativeWindow;
use polymer_banner::BannerTextures;
use polymer_composition::VideoImages;
use polymer_composition::{
    CompositionScene, ShellCompositionGroup, ShellRasterChunk, SurfaceLayer, window_of,
};
use polymer_mipmap::MipTextures;
use polymer_shader::ShaderTextures;
use std::{error::Error, ops::ControlFlow};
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
    effects: ShaderTextures,
    pub(crate) videos: Videos,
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
            effects: ShaderTextures::default(),
            videos: Videos::default(),
        })
    }

    fn render_captures(&mut self, scene: &CompositionScene) -> Result<(), Box<dyn Error>> {
        self.effects.begin_frame();
        self.effects
            .retain_captures(|key| scene.captures.iter().any(|capture| capture.key == key));
        for capture in &scene.captures {
            let mut encoded = vello::Scene::new();
            VelloScenePainter::new(&mut encoded)
                .append_scene(capture.scene.clone(), Affine::IDENTITY);
            self.draw_banners(&encoded);
            let texture = self
                .effects
                .capture_texture(capture.key)
                .filter(|texture| {
                    (texture.width(), texture.height()) == (capture.width, capture.height)
                })
                .unwrap_or_else(|| {
                    self.device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("Polymer shell capture"),
                        size: wgpu::Extent3d {
                            width: capture.width,
                            height: capture.height,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        usage: wgpu::TextureUsages::STORAGE_BINDING
                            | wgpu::TextureUsages::TEXTURE_BINDING
                            | wgpu::TextureUsages::COPY_SRC,
                        view_formats: &[],
                    })
                });
            self.renderer.render_to_texture(
                &self.device,
                &self.queue,
                &encoded,
                &texture.create_view(&Default::default()),
                &RenderParams {
                    base_color: peniko::Color::TRANSPARENT,
                    width: capture.width,
                    height: capture.height,
                    antialiasing_method: AaConfig::Area,
                },
            )?;
            self.effects
                .capture(&self.device, &self.queue, capture.key, texture);
        }
        Ok(())
    }

    /// Draws the banners, models and mipmapped images `scene` places, and points each one's
    /// placeholder at its texture.
    fn draw_banners(&mut self, scene: &vello::Scene) {
        for patch in &scene.encoding().resources.patches {
            let vello_encoding::Patch::Image { image, .. } = patch else {
                continue;
            };
            let video = self.videos.texture(image);
            let playing = video.is_some();
            let prepared = video.or_else(|| {
                self.banners
                    .prepare(&self.device, &self.queue, image)
                    .or_else(|| self.mips.prepare(&self.device, &self.queue, image))
            });
            let prepared = self
                .effects
                .prepare(&self.device, &self.queue, image, prepared, || {
                    self.mips.texture(image)
                });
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
            if playing
                || self.effects.is_rendered(image)
                || self.banners.is_rendered(image)
                || self.mips.texture(image).is_some()
            {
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
    pub(crate) gpu: Device,
    blitter: wgpu::util::TextureBlitter,
    overlay: OverlayPainter,
    backdrops: Backdrops,
    damage: Damage,
    layers: Layers,
    batch: RasterBatch,
    last_quads: Option<Vec<Quad>>,
    /// The shell as last drawn, and the texture its damaged region is redrawn in.
    target: Option<[(wgpu::Texture, wgpu::TextureView); 2]>,
}

/// What one vello render of the scene paints.
struct Painting<'a> {
    scene: &'a CompositionScene,
    surfaces: &'a [SurfaceLayer],
    backdrops: &'a Backdrops,
    /// The group to stop short of, leaving out it and everything painted after it.
    stop: Option<u64>,
    /// The part of the scene painted; content wholly outside it is left out.
    region: kurbo::Rect,
}

enum Pass<'a> {
    Record(&'a mut Vec<Beneath>),
    Draw(VelloScenePainter<'static, 'a>),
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
        let backdrops = Backdrops::new(&gpu.device);
        let layers = Layers::new(&gpu.device, config.format);
        Ok(Self {
            surface: Some(surface),
            config,
            gpu,
            blitter,
            overlay,
            backdrops,
            damage: Damage::default(),
            layers,
            batch: RasterBatch::default(),
            last_quads: None,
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
        self.last_quads = None;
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
    ) -> Result<bool, Box<dyn Error>> {
        let Some(surface) = &self.surface else {
            return Ok(true);
        };
        let (width, height) = (scene.width.max(1), scene.height.max(1));
        if (self.config.width, self.config.height) != (width, height) {
            self.last_quads = None;
            self.config.width = width;
            self.config.height = height;
            surface.configure(&self.gpu.device, &self.config);
        }
        if self
            .target
            .as_ref()
            .is_none_or(|[(texture, _), _]| (texture.width(), texture.height()) != (width, height))
        {
            let texture = |usage| {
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
                    usage,
                    view_formats: &[],
                });
                let view = texture.create_view(&Default::default());
                (texture, view)
            };
            self.target = Some([
                texture(wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST),
                texture(wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC),
            ]);
            self.damage.invalidate();
        }
        let Some([(texture, target), (scratch, view)]) = self.target.clone() else {
            return Ok(true);
        };
        let viewport = kurbo::Rect::new(0., 0., f64::from(width), f64::from(height));
        self.gpu
            .videos
            .begin(&self.gpu.device, &self.gpu.queue, &mut self.gpu.renderer);
        for image in self.gpu.mips.begin_frame(scene.mip_generation) {
            self.gpu.renderer.override_image(&image, None);
        }
        self.gpu.render_captures(scene)?;
        let mut blurred = scene
            .composition_groups
            .iter()
            .filter(|group| window_of(group.id) == 0)
            .filter_map(|group| Some((group.z_order, group.id, group.backdrop_blur?)))
            .collect::<Vec<_>>();
        blurred.sort_by_key(|(z_order, ..)| *z_order);
        let groups = blurred.iter().map(|(_, id, _)| *id).collect::<Vec<_>>();
        self.backdrops.retain(&mut self.gpu.renderer, &groups);
        let mut reblurred = Vec::new();
        for (_, group, blur) in blurred {
            let mut beneath = vec![
                Beneath::Viewport(width, height),
                Beneath::Mips(scene.mip_generation),
                Beneath::Blur(blur.deviation),
            ];
            Painting {
                scene,
                surfaces,
                backdrops: &self.backdrops,
                stop: Some(group),
                region: viewport,
            }
            .visit(&mut Pass::Record(&mut beneath));
            if self
                .backdrops
                .cached(group, &beneath, &self.gpu.banners, &self.gpu.videos)
            {
                continue;
            }
            let backdrop = self.backdrops.target(
                &self.gpu.device,
                &mut self.gpu.renderer,
                group,
                (width, height),
            );
            self.render(scene, surfaces, Some(group), &backdrop, viewport, REDUCTION)?;
            reblurred.push(group);
            self.backdrops.blur(
                &self.gpu.device,
                &self.gpu.queue,
                &mut self.gpu.renderer,
                group,
                blur.deviation,
                beneath,
            );
        }
        let quads = match surfaces.is_empty().then(|| Layers::steps(scene)).flatten() {
            Some(steps) => Some(self.layer(steps, &reblurred)?),
            None => None,
        };
        let banners = &self.gpu.banners;
        let damage = match quads {
            Some(_) => {
                self.damage.invalidate();
                None
            }
            None => self
                .damage
                .update(scene, surfaces, &reblurred, |image| {
                    banners.is_animated(image)
                        || self.gpu.effects.is_animated(image)
                        || self.gpu.videos.updated(image)
                })
                .into_iter()
                .reduce(|region, other| region.union(other)),
        };
        if let Some(region) = damage {
            self.render(scene, surfaces, None, &view, region, 1)?;
        }
        let released = self.gpu.banners.release_stale();
        for image in released
            .into_iter()
            .chain(self.gpu.mips.release_stale())
            .chain(self.gpu.effects.release_stale())
        {
            self.gpu.renderer.override_image(&image, None);
        }
        if overlay.is_none() && quads.is_some() && self.last_quads == quads {
            return Ok(true);
        }
        self.last_quads = None;
        let Some(surface) = &self.surface else {
            return Ok(true);
        };
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            status => {
                self.damage.invalidate();
                match status {
                    wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                        surface.configure(&self.gpu.device, &self.config);
                        return Ok(false);
                    }
                    wgpu::CurrentSurfaceTexture::Timeout => return Ok(false),
                    _ => return Ok(true),
                }
            }
        };
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        if let Some(region) = damage {
            encoder.copy_texture_to_texture(
                scratch.as_image_copy(),
                wgpu::TexelCopyTextureInfo {
                    origin: wgpu::Origin3d {
                        x: region.x0 as u32,
                        y: region.y0 as u32,
                        z: 0,
                    },
                    ..texture.as_image_copy()
                },
                wgpu::Extent3d {
                    width: region.width() as u32,
                    height: region.height() as u32,
                    depth_or_array_layers: 1,
                },
            );
        }
        let view = frame.texture.create_view(&Default::default());
        match &quads {
            Some(quads) => self.layers.composite(
                &self.gpu.device,
                &self.gpu.queue,
                &mut encoder,
                &view,
                (width, height),
                quads,
            ),
            None => self
                .blitter
                .copy(&self.gpu.device, &mut encoder, &target, &view),
        }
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
        if overlay.is_none() {
            self.last_quads = quads.filter(|items| {
                !items
                    .iter()
                    .any(|quad| matches!(quad.source, Source::Banner(..)))
            });
        }
        Ok(true)
    }

    /// Renders the `region` of `scene` into `target`, `reduction` times smaller and short
    /// of the group `stop` when given.
    fn render(
        &mut self,
        scene: &CompositionScene,
        surfaces: &[SurfaceLayer],
        stop: Option<u64>,
        target: &wgpu::TextureView,
        region: kurbo::Rect,
        reduction: u32,
    ) -> Result<(), Box<dyn Error>> {
        let painting = Painting {
            scene,
            surfaces,
            backdrops: &self.backdrops,
            stop,
            region,
        };
        let encoded = painting.encode();
        self.gpu.draw_banners(&encoded);
        let mut placed = vello::Scene::new();
        let origin = Affine::translate(-region.origin().to_vec2());
        placed.append(
            &encoded,
            Some(Affine::scale(1. / f64::from(reduction)) * origin),
        );
        self.gpu.renderer.render_to_texture(
            &self.gpu.device,
            &self.gpu.queue,
            &placed,
            target,
            &RenderParams {
                base_color: vello::peniko::Color::TRANSPARENT,
                width: (region.width() as u32).max(1).div_ceil(reduction),
                height: (region.height() as u32).max(1).div_ceil(reduction),
                antialiasing_method: AaConfig::Area,
            },
        )?;
        Ok(())
    }

    fn layer(&mut self, steps: Vec<Step>, reblurred: &[u64]) -> Result<Vec<Quad>, Box<dyn Error>> {
        let planes = steps
            .iter()
            .filter(|step| matches!(step, Step::Plane(_)))
            .count();
        let alone = steps
            .iter()
            .filter_map(|step| match step {
                Step::Group(key, _, _, None) => Some(*key),
                _ => None,
            })
            .collect::<Vec<_>>();
        self.layers.retain(&alone, planes);
        let viewport = kurbo::Rect::new(
            0.,
            0.,
            f64::from(self.config.width),
            f64::from(self.config.height),
        );
        let mut quads = Vec::new();
        let mut plane = 0;
        for step in &steps {
            match step {
                Step::Plane(scene) => {
                    let visible =
                        kurbo::Rect::new(0., 0., f64::from(scene.width), f64::from(scene.height));
                    if self.plane(Slot::Root(plane), scene, reblurred, visible) {
                        quads.push(Quad {
                            source: Source::Plane(plane),
                            transform: Affine::IDENTITY,
                            projection: None,
                            opacity: 1.,
                            blend: peniko::Mix::Normal,
                        });
                    }
                    plane += 1;
                }
                Step::Group(_, group, _, Some(direct)) => {
                    if group.opacity <= 0.
                        || direct
                            .bounds(group.transform)
                            .inflate(1., 1.)
                            .intersect(viewport)
                            .area()
                            <= 0.
                    {
                        continue;
                    }
                    let gpu = &mut self.gpu;
                    let texture = if VideoImages::video(&direct.image).is_some() {
                        gpu.videos.direct(&direct.image)
                    } else {
                        if !gpu.banners.is_rendered(&direct.image)
                            || gpu.banners.is_animated(&direct.image)
                        {
                            gpu.banners.prepare(&gpu.device, &gpu.queue, &direct.image);
                        }
                        gpu.banners.texture(&direct.image).cloned()
                    };
                    let Some(texture) = texture else {
                        continue;
                    };
                    let (source, transform) =
                        direct.source(self.layers.bind(&self.gpu.device, &texture));
                    quads.push(Quad {
                        source,
                        transform: group.transform * transform,
                        projection: None,
                        opacity: group.opacity.clamp(0., 1.),
                        blend: group.blend,
                    });
                }
                Step::Group(key, group, scene, None) => {
                    if group.opacity <= 0. {
                        continue;
                    }
                    let visible = if group.projection.is_none()
                        && group.transform.determinant().abs() > f64::EPSILON
                    {
                        group
                            .transform
                            .inverse()
                            .transform_rect_bbox(viewport)
                            .inflate(2., 2.)
                    } else {
                        kurbo::Rect::new(0., 0., f64::from(scene.width), f64::from(scene.height))
                    };
                    if !self.plane(Slot::Group(*key), scene, reblurred, visible) {
                        continue;
                    }
                    quads.push(Quad {
                        source: Source::Group(*key),
                        transform: group.transform,
                        projection: group.projection,
                        opacity: group.opacity.clamp(0., 1.),
                        blend: group.blend,
                    });
                }
            }
        }
        self.batch
            .render(&self.gpu.device, &self.gpu.queue, &mut self.gpu.renderer)?;
        Ok(quads)
    }

    fn plane(
        &mut self,
        slot: Slot,
        scene: &CompositionScene,
        reblurred: &[u64],
        visible: kurbo::Rect,
    ) -> bool {
        if scene.raster_chunks.is_empty() && scene.composition_groups.is_empty() {
            return false;
        }
        let size = (scene.width.max(1), scene.height.max(1));
        let visible = kurbo::Rect::new(
            (visible.x0 / 128.).floor() * 128.,
            (visible.y0 / 128.).floor() * 128.,
            (visible.x1 / 128.).ceil() * 128.,
            (visible.y1 / 128.).ceil() * 128.,
        )
        .intersect(kurbo::Rect::new(
            0.,
            0.,
            f64::from(size.0),
            f64::from(size.1),
        ));
        if visible.area() <= 0. {
            return false;
        }
        let plane = self.layers.plane(slot);
        if plane
            .target
            .as_ref()
            .is_none_or(|target| (target.texture.width(), target.texture.height()) != size)
        {
            let target = self.layers.target(&self.gpu.device, size);
            let plane = self.layers.plane(slot);
            plane.target = Some(target);
            plane.damage.invalidate();
            plane.filled = kurbo::Rect::ZERO;
        }
        let banners = &self.gpu.banners;
        let regions = self
            .layers
            .plane(slot)
            .damage
            .update(scene, &[], reblurred, |image| {
                banners.is_animated(image)
                    || self.gpu.effects.is_animated(image)
                    || self.gpu.videos.updated(image)
            });
        for region in self.layers.plane(slot).regions(regions, visible) {
            if region.area() <= 0. {
                continue;
            }
            let encoded = Painting {
                scene,
                surfaces: &[],
                backdrops: &self.backdrops,
                stop: None,
                region,
            }
            .encode();
            self.gpu.draw_banners(&encoded);
            let Some(target) = &self.layers.plane(slot).target else {
                return true;
            };
            self.last_quads = None;
            self.batch.push(encoded, region, target.texture.clone());
        }
        true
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

impl Painting<'_> {
    fn encode(&self) -> vello::Scene {
        let mut encoded = vello::Scene::new();
        self.visit(&mut Pass::Draw(VelloScenePainter::new(&mut encoded)));
        encoded
    }

    fn visit(&self, pass: &mut Pass<'_>) {
        for segment in 0.. {
            let mut seen = Vec::new();
            if self
                .paint(pass, None, Affine::IDENTITY, segment, &mut seen)
                .is_break()
            {
                break;
            }
            let Some(surface) = seen.get(segment) else {
                break;
            };
            if let Pass::Draw(painter) = pass {
                Presenter::clear(painter, surface);
            }
        }
    }

    /// Paints the content between the `segment`th surface in paint order and
    /// the next, recording the surfaces it passes in `seen`. Breaks at `stop`. `space`
    /// maps `parent`'s space to the scene's.
    fn paint<'a>(
        &'a self,
        pass: &mut Pass<'_>,
        parent: Option<u64>,
        space: Affine,
        segment: usize,
        seen: &mut Vec<&'a SurfaceLayer>,
    ) -> ControlFlow<()> {
        let chunks = self
            .scene
            .raster_chunks
            .iter()
            .filter(|chunk| chunk.group == parent && chunk.id.window() == 0)
            .map(|chunk| (chunk.z_order, Item::Chunk(chunk)));
        let groups = self
            .scene
            .composition_groups
            .iter()
            .filter(|group| group.parent == parent && window_of(group.id) == 0)
            .map(|group| (group.z_order, Item::Group(group)));
        let holes = self
            .surfaces
            .iter()
            .filter(|surface| surface.parent == parent)
            .map(|surface| (surface.z_order, Item::Surface(surface)));
        let mut items = chunks.chain(groups).chain(holes).collect::<Vec<_>>();
        items.sort_by_key(|(z_order, _)| *z_order);
        let cover = parent.is_none().then(|| self.cover()).flatten();
        if let Some((_, outside)) = &cover
            && let Pass::Draw(painter) = pass
        {
            painter.push_layer(
                peniko::Fill::EvenOdd,
                peniko::Mix::Normal,
                1.,
                Affine::IDENTITY,
                outside,
                None,
                None,
            );
        }
        let mut covering = cover.as_ref().map(|(group, _)| *group);
        for (_, item) in items {
            if let Item::Group(group) = item
                && covering == Some(group.id)
                && let Pass::Draw(painter) = pass
            {
                painter.pop_layer();
                covering = None;
            }
            match item {
                Item::Chunk(chunk) if seen.len() == segment && space.determinant() != 0. => {
                    match pass {
                        Pass::Record(beneath) => {
                            beneath.push(Beneath::Chunk(chunk.bounds, chunk.scene.clone()))
                        }
                        Pass::Draw(painter) => {
                            let origin = chunk.bounds.origin().to_vec2();
                            let region = space.inverse().transform_rect_bbox(self.region);
                            painter.append_scene(
                                chunk.scene.culled(region - origin),
                                space * Affine::translate(origin),
                            );
                        }
                    }
                }
                Item::Chunk(_) => {}
                Item::Group(group) => self.group(pass, group, space, segment, seen)?,
                Item::Surface(surface) => {
                    if let Pass::Record(beneath) = pass {
                        beneath.push(Beneath::Surface(surface.clone()));
                    }
                    seen.push(surface);
                }
            }
        }
        if covering.is_some()
            && let Pass::Draw(painter) = pass
        {
            painter.pop_layer();
        }
        ControlFlow::Continue(())
    }

    /// The opaque root group whose blurred backdrop hides everything beneath it,
    /// and the part of the scene outside it.
    fn cover(&self) -> Option<(u64, kurbo::BezPath)> {
        if self.stop.is_some() || !self.surfaces.is_empty() {
            return None;
        }
        let size = (self.scene.width.max(1), self.scene.height.max(1));
        let group = self
            .scene
            .composition_groups
            .iter()
            .filter(|group| group.parent.is_none() && window_of(group.id) == 0)
            .filter(|group| {
                group.opacity >= 1. && group.backdrop_blur.is_some_and(|blur| blur.glass.is_some())
            })
            .filter(|group| group.transform == Affine::IDENTITY)
            .filter(|group| self.backdrops.brush(group.id, size).is_some())
            .min_by_key(|group| group.z_order)?;
        let radius = f64::from(group.backdrop_blur?.radius);
        let scene = kurbo::Rect::new(0., 0., f64::from(size.0), f64::from(size.1));
        let mut outside = scene.to_path(0.1);
        outside.extend(group.bounds.to_rounded_rect(radius).path_elements(0.1));
        Some((group.id, outside))
    }

    /// Paints `group` in its layer, over its blurred backdrop when it has one. `space` maps
    /// its parent's space to the scene's.
    fn group<'a>(
        &'a self,
        pass: &mut Pass<'_>,
        group: &'a ShellCompositionGroup,
        space: Affine,
        segment: usize,
        seen: &mut Vec<&'a SurfaceLayer>,
    ) -> ControlFlow<()> {
        let active = seen.len() == segment;
        if active && self.stop == Some(group.id) {
            return ControlFlow::Break(());
        }
        let space = space * group.transform;
        let painter = match pass {
            Pass::Record(beneath) => {
                beneath.push(Beneath::Group(group.id, group.opacity, group.bounds, space));
                if active
                    && let Some(blur) = group.backdrop_blur
                    && let Some(revision) = self.backdrops.revision(group.id)
                {
                    beneath.push(Beneath::Backdrop(group.id, revision, blur.radius));
                }
                let flow = self.paint(pass, Some(group.id), space, segment, seen);
                if let Pass::Record(beneath) = pass {
                    beneath.push(Beneath::End);
                }
                return flow;
            }
            Pass::Draw(painter) => painter,
        };
        painter.push_layer(
            peniko::Fill::NonZero,
            peniko::Mix::Normal,
            group.opacity.clamp(0., 1.),
            space,
            &group.bounds,
            None,
            None,
        );
        let size = (self.scene.width.max(1), self.scene.height.max(1));
        let backdrop = group
            .backdrop_blur
            .zip(self.backdrops.brush(group.id, size))
            .filter(|_| active);
        if let Some((blur, (brush, transform))) = backdrop {
            painter.push_layer(
                peniko::Fill::NonZero,
                peniko::Mix::Normal,
                1.,
                space,
                &group.bounds.to_rounded_rect(f64::from(blur.radius)),
                None,
                None,
            );
            painter.draw_image(brush.as_ref(), transform);
            painter.pop_layer();
        }
        let flow = self.paint(pass, Some(group.id), space, segment, seen);
        if let Pass::Draw(painter) = pass {
            painter.pop_layer();
        }
        flow
    }
}
