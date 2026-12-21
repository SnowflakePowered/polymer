mod painter;

pub(crate) use painter::Painter;

use crate::gpu::{Batch, Gpu};
use std::error::Error;
use vello::wgpu;
use winit::dpi::PhysicalSize;

/// The window's swapchain and the painter that composites batches into it.
pub(crate) struct FrameRenderer {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    painter: Painter,
    alpha_modes: Vec<wgpu::CompositeAlphaMode>,
}

impl FrameRenderer {
    pub fn new(
        gpu: &Gpu,
        surface: wgpu::Surface<'static>,
        size: PhysicalSize<u32>,
    ) -> Result<Self, Box<dyn Error>> {
        let capabilities = surface.get_capabilities(&gpu.adapter);
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or("the window surface is not supported by the adapter")?;
        config.format = capabilities
            .formats
            .iter()
            .copied()
            .find(|format| !format.is_srgb())
            .unwrap_or(config.format);
        config.present_mode = wgpu::PresentMode::Fifo;
        if capabilities
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::Opaque)
        {
            config.alpha_mode = wgpu::CompositeAlphaMode::Opaque;
        }
        surface.configure(&gpu.device, &config);
        Ok(Self {
            painter: Painter::new(gpu, config.format),
            alpha_modes: capabilities.alpha_modes,
            surface,
            config,
        })
    }

    /// Rounds the window's corners to `radius` physical pixels over a
    /// see-through surface, where the window system composites alpha.
    pub fn set_radius(&mut self, gpu: &Gpu, radius: f32) {
        let mode = match radius > 0.0 {
            true => wgpu::CompositeAlphaMode::PreMultiplied,
            false => wgpu::CompositeAlphaMode::Opaque,
        };
        if self.config.alpha_mode == mode || !self.alpha_modes.contains(&mode) {
            return;
        }
        self.config.alpha_mode = mode;
        self.surface.configure(&gpu.device, &self.config);
    }

    pub fn size(&self) -> PhysicalSize<u32> {
        PhysicalSize::new(self.config.width, self.config.height)
    }

    pub fn resize(&mut self, gpu: &Gpu, size: PhysicalSize<u32>) {
        if size.width == 0 || size.height == 0 || size == self.size() {
            return;
        }
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&gpu.device, &self.config);
    }

    fn acquire(&self, gpu: &Gpu) -> Option<wgpu::SurfaceTexture> {
        match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => Some(texture),
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&gpu.device, &self.config);
                None
            }
            _ => None,
        }
    }

    /// Draws `batches` in order over an opaque clear, then rounds the
    /// corners when the surface composites alpha. Returns false when the
    /// swapchain had no image to present.
    pub fn present(&mut self, gpu: &Gpu, batches: &[Batch<'_>], radius: f32) -> bool {
        let Some(frame) = self.acquire(gpu) else {
            return false;
        };
        let rounded = self.config.alpha_mode == wgpu::CompositeAlphaMode::PreMultiplied;
        let radius = if rounded { radius } else { 0.0 };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let size = [self.config.width, self.config.height];
        self.painter
            .draw(gpu, &mut encoder, &view, batches, size, radius);
        gpu.queue.submit([encoder.finish()]);
        gpu.queue.present(frame);
        true
    }
}
