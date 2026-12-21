use anyrender::PaintScene;
use anyrender_vello::VelloScenePainter;
use kurbo::Affine;
use polymer_composition::{CompositionScene, window_of};
use std::error::Error;
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, wgpu};
use winit::window::Window;

pub(crate) struct Device {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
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
        })
    }
}

pub(crate) struct Presenter {
    surface: Option<wgpu::Surface<'static>>,
    config: wgpu::SurfaceConfiguration,
    gpu: Device,
    blitter: wgpu::util::TextureBlitter,
    target: Option<(wgpu::Texture, wgpu::TextureView)>,
}

impl Presenter {
    /// # Safety
    /// `window` must outlive the presenter.
    pub(crate) unsafe fn new(gpu: Device, window: &Window) -> Result<Self, Box<dyn Error>> {
        let surface = unsafe { Self::create_surface(&gpu, window)? };
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or("the window surface is not supported by the adapter")?;
        config.format = config.format.remove_srgb_suffix();
        config.usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        surface.configure(&gpu.device, &config);
        let blitter = wgpu::util::TextureBlitter::new(&gpu.device, config.format);
        Ok(Self {
            surface: Some(surface),
            config,
            gpu,
            blitter,
            target: None,
        })
    }

    /// # Safety
    /// `window` must outlive the surface.
    unsafe fn create_surface(gpu: &Device, window: &Window) -> Result<wgpu::Surface<'static>, Box<dyn Error>> {
        Ok(unsafe {
            gpu.instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::from_display_and_window(window, window)?)?
        })
    }

    /// Releases the surface before its native window is destroyed.
    pub(crate) fn suspend(&mut self) {
        self.surface = None;
    }

    /// # Safety
    /// `window` must outlive the presenter.
    pub(crate) unsafe fn resume(&mut self, window: &Window) -> Result<(), Box<dyn Error>> {
        let surface = unsafe { Self::create_surface(&self.gpu, window)? };
        surface.configure(&self.gpu.device, &self.config);
        self.surface = Some(surface);
        Ok(())
    }

    pub(crate) fn present(&mut self, scene: &CompositionScene) -> Result<(), Box<dyn Error>> {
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
        let mut encoded = vello::Scene::new();
        Self::paint(&mut VelloScenePainter::new(&mut encoded), scene, None);
        self.gpu.renderer.render_to_texture(
            &self.gpu.device,
            &self.gpu.queue,
            &encoded,
            target,
            &RenderParams {
                base_color: vello::peniko::Color::BLACK,
                width,
                height,
                antialiasing_method: AaConfig::Area,
            },
        )?;
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        let view = frame.texture.create_view(&Default::default());
        self.blitter
            .copy(&self.gpu.device, &mut encoder, target, &view);
        self.gpu.queue.submit([encoder.finish()]);
        self.gpu.queue.present(frame);
        Ok(())
    }

    fn paint(painter: &mut VelloScenePainter, scene: &CompositionScene, parent: Option<u64>) {
        let chunks = scene
            .raster_chunks
            .iter()
            .filter(|chunk| chunk.group == parent && chunk.id.window() == 0)
            .map(|chunk| (chunk.z_order, Some(chunk), None));
        let groups = scene
            .composition_groups
            .iter()
            .filter(|group| group.parent == parent && window_of(group.id) == 0)
            .map(|group| (group.z_order, None, Some(group)));
        let mut items = chunks.chain(groups).collect::<Vec<_>>();
        items.sort_by_key(|(z_order, ..)| *z_order);
        for (_, chunk, group) in items {
            if let Some(chunk) = chunk {
                painter.append_scene(
                    chunk.scene.clone(),
                    Affine::translate((chunk.bounds.x0, chunk.bounds.y0)),
                );
            }
            if let Some(group) = group {
                painter.push_layer(
                    peniko::Fill::NonZero,
                    peniko::Mix::Normal,
                    group.opacity.clamp(0., 1.),
                    Affine::IDENTITY,
                    &group.bounds,
                    None,
                    None,
                );
                Self::paint(painter, scene, Some(group.id));
                painter.pop_layer();
            }
        }
    }
}
