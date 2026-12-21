mod clock;
mod painter;
mod swapchain;

pub(crate) use clock::PresentClock;
pub(crate) use painter::Painter;

use crate::gpu::{Batch, Gpu};
use clock::ClockTarget;
use std::{error::Error, sync::Arc};
use swapchain::Swapchain;
use vello::wgpu;
use winit::dpi::PhysicalSize;

/// A window's swapchain and the painter that composites batches into it.
pub(crate) struct FrameRenderer {
    swapchain: Swapchain,
    painter: Painter,
    _surface: wgpu::Surface<'static>,
}

impl FrameRenderer {
    pub fn new(
        gpu: &Gpu,
        surface: wgpu::Surface<'static>,
        size: PhysicalSize<u32>,
    ) -> Result<Self, Box<dyn Error>> {
        let swapchain = Swapchain::new(gpu, &surface, (size.width, size.height))?;
        Ok(Self {
            painter: Painter::new(gpu, swapchain.format()),
            swapchain,
            _surface: surface,
        })
    }

    /// What a clock waits on to learn when this window's presents land.
    pub fn clock(&self) -> Option<Arc<ClockTarget>> {
        self.swapchain.clock()
    }

    /// Rounds the window's corners to `radius` physical pixels over a
    /// see-through surface, where the window system composites alpha.
    pub fn set_radius(&mut self, radius: f32) {
        self.swapchain.set_premultiplied(radius > 0.0);
    }

    pub fn size(&self) -> PhysicalSize<u32> {
        let (width, height) = self.swapchain.requested();
        PhysicalSize::new(width, height)
    }

    pub fn resize(&mut self, size: PhysicalSize<u32>) {
        if size.width > 0 && size.height > 0 {
            self.swapchain.resize((size.width, size.height));
        }
    }

    /// Draws `batches` in order over an opaque clear, then rounds the
    /// corners when the surface composites alpha. Returns false when the
    /// swapchain had no image to present.
    pub fn present(&mut self, gpu: &Gpu, batches: &[Batch<'_>], radius: f32) -> bool {
        match self.draw(gpu, batches, radius) {
            Ok(presented) => presented,
            Err(error) => {
                tracing::warn!(%error, "polymer: presenting the window failed");
                false
            }
        }
    }

    fn draw(
        &mut self,
        gpu: &Gpu,
        batches: &[Batch<'_>],
        radius: f32,
    ) -> Result<bool, Box<dyn Error>> {
        let radius = if self.swapchain.premultiplied() {
            radius
        } else {
            0.0
        };
        let Some((index, texture)) = self.swapchain.acquire(gpu)? else {
            return Ok(false);
        };
        let extent = self.swapchain.extent();
        let view = texture.create_view(&Default::default());
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        self.painter
            .draw(gpu, &mut encoder, &view, batches, extent, radius);
        self.swapchain.present(gpu, encoder, index)?;
        Ok(true)
    }
}
