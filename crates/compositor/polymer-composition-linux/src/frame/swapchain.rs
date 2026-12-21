use super::clock::ClockTarget;
use crate::gpu::{Gpu, Vulkan};
use ash::vk;
use std::{
    error::Error,
    sync::{Arc, atomic::Ordering},
};
use vello::wgpu::{self, hal};

const FORMATS: [vk::Format; 2] = [vk::Format::B8G8R8A8_UNORM, vk::Format::R8G8B8A8_UNORM];

struct Image {
    texture: wgpu::Texture,
    rendered: vk::Semaphore,
}

/// The window's swapchain, made on wgpu's device rather than by wgpu so that
/// each present carries an id a clock can wait on.
pub(crate) struct Swapchain {
    vulkan: Vulkan,
    loader: ash::khr::swapchain::Device,
    surfaces: ash::khr::surface::Instance,
    surface: vk::SurfaceKHR,
    raw: vk::SwapchainKHR,
    format: vk::SurfaceFormatKHR,
    requested: vk::Extent2D,
    extent: vk::Extent2D,
    alpha: vk::CompositeAlphaFlagsKHR,
    images: Vec<Image>,
    acquired: vk::Fence,
    stale: bool,
    clock: Option<Arc<ClockTarget>>,
}

impl Swapchain {
    pub fn new(
        gpu: &Gpu,
        surface: &wgpu::Surface<'static>,
        (width, height): (u32, u32),
    ) -> Result<Self, Box<dyn Error>> {
        let vulkan = gpu.vulkan().ok_or("the compositor device is not Vulkan")?;
        let surface = unsafe { surface.as_hal::<hal::api::Vulkan>() }
            .and_then(|surface| unsafe { surface.raw_native_handle() })
            .ok_or("the window surface is not Vulkan")?;
        let surfaces = ash::khr::surface::Instance::new(&vulkan.entry, &vulkan.instance);
        let formats = unsafe {
            surfaces.get_physical_device_surface_formats(vulkan.physical_device, surface)?
        };
        let format = FORMATS
            .iter()
            .find_map(|wanted| formats.iter().find(|format| format.format == *wanted))
            .copied()
            .ok_or("the window surface has no 8-bit UNORM format")?;
        let acquired = unsafe {
            vulkan
                .device
                .create_fence(&vk::FenceCreateInfo::default(), None)?
        };
        let extent = vk::Extent2D { width, height };
        let mut swapchain = Self {
            loader: ash::khr::swapchain::Device::new(&vulkan.instance, &vulkan.device),
            clock: gpu.pacing.then(Arc::default),
            vulkan,
            surfaces,
            surface,
            raw: vk::SwapchainKHR::null(),
            format,
            requested: extent,
            extent,
            alpha: vk::CompositeAlphaFlagsKHR::OPAQUE,
            images: Vec::new(),
            acquired,
            stale: true,
        };
        swapchain.alpha = swapchain.alpha_mode(false);
        Ok(swapchain)
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        match self.format.format {
            vk::Format::R8G8B8A8_UNORM => wgpu::TextureFormat::Rgba8Unorm,
            _ => wgpu::TextureFormat::Bgra8Unorm,
        }
    }

    pub fn clock(&self) -> Option<Arc<ClockTarget>> {
        self.clock.clone()
    }

    pub fn requested(&self) -> (u32, u32) {
        (self.requested.width, self.requested.height)
    }

    pub fn extent(&self) -> [u32; 2] {
        [self.extent.width, self.extent.height]
    }

    pub fn premultiplied(&self) -> bool {
        self.alpha == vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED
    }

    pub fn resize(&mut self, (width, height): (u32, u32)) {
        if (width, height) != self.requested() {
            self.requested = vk::Extent2D { width, height };
            self.stale = true;
        }
    }

    /// Composites alpha with the window system when `premultiplied` and the
    /// surface allows it, or presents opaque.
    pub fn set_premultiplied(&mut self, premultiplied: bool) {
        let alpha = self.alpha_mode(premultiplied);
        if alpha != self.alpha {
            self.alpha = alpha;
            self.stale = true;
        }
    }

    fn alpha_mode(&self, premultiplied: bool) -> vk::CompositeAlphaFlagsKHR {
        let supported = unsafe {
            self.surfaces
                .get_physical_device_surface_capabilities(self.vulkan.physical_device, self.surface)
        }
        .map_or(vk::CompositeAlphaFlagsKHR::OPAQUE, |capabilities| {
            capabilities.supported_composite_alpha
        });
        [
            (premultiplied, vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED),
            (true, vk::CompositeAlphaFlagsKHR::OPAQUE),
            (true, vk::CompositeAlphaFlagsKHR::INHERIT),
        ]
        .into_iter()
        .find(|(wanted, mode)| *wanted && supported.contains(*mode))
        .map_or(vk::CompositeAlphaFlagsKHR::OPAQUE, |(_, mode)| mode)
    }

    /// Replaces the swapchain at the requested size once nothing on the
    /// queue still uses its images.
    fn create(&mut self, gpu: &Gpu) -> Result<(), Box<dyn Error>> {
        let capabilities = unsafe {
            self.surfaces.get_physical_device_surface_capabilities(
                self.vulkan.physical_device,
                self.surface,
            )?
        };
        let extent = match capabilities.current_extent.width {
            u32::MAX => self.requested,
            _ => capabilities.current_extent,
        };
        if extent.width == 0 || extent.height == 0 {
            return Ok(());
        }
        let mut count = capabilities.min_image_count.max(2) + 1;
        if capabilities.max_image_count > 0 {
            count = count.min(capabilities.max_image_count);
        }
        let old = self.raw;
        let info = vk::SwapchainCreateInfoKHR::default()
            .surface(self.surface)
            .min_image_count(count)
            .image_format(self.format.format)
            .image_color_space(self.format.color_space)
            .image_extent(extent)
            .image_array_layers(1)
            .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
            .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
            .pre_transform(capabilities.current_transform)
            .composite_alpha(self.alpha)
            .present_mode(vk::PresentModeKHR::FIFO)
            .clipped(true)
            .old_swapchain(old);
        let raw = unsafe { self.loader.create_swapchain(&info, None)? };
        let target = self.clock.clone();
        let mut clock = target.as_ref().map(|clock| clock.swapchain.lock());
        unsafe { self.vulkan.device.device_wait_idle()? };
        self.release();
        unsafe { self.loader.destroy_swapchain(old, None) };
        self.raw = raw;
        if let Some(swapchain) = clock.as_deref_mut() {
            *swapchain = raw;
        }
        drop(clock);
        self.extent = extent;
        self.stale = false;
        for image in unsafe { self.loader.get_swapchain_images(raw)? } {
            let texture = gpu.wrap(
                image,
                self.format.format,
                (extent.width, extent.height),
                (
                    wgpu::TextureUsages::RENDER_ATTACHMENT,
                    wgpu::TextureUses::UNINITIALIZED,
                ),
                Box::new(|| {}),
            )?;
            let rendered = unsafe {
                self.vulkan
                    .device
                    .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?
            };
            self.images.push(Image { texture, rendered });
        }
        Ok(())
    }

    fn release(&mut self) {
        for image in self.images.drain(..) {
            unsafe { self.vulkan.device.destroy_semaphore(image.rendered, None) };
        }
    }

    /// The next image to draw into, recreating the swapchain first when it
    /// no longer matches the window.
    pub fn acquire(&mut self, gpu: &Gpu) -> Result<Option<(u32, wgpu::Texture)>, Box<dyn Error>> {
        if self.stale {
            self.create(gpu)?;
        }
        if self.raw == vk::SwapchainKHR::null() || self.stale {
            return Ok(None);
        }
        let acquired = unsafe {
            self.loader
                .acquire_next_image(self.raw, u64::MAX, vk::Semaphore::null(), self.acquired)
        };
        let index = match acquired {
            Ok((index, suboptimal)) => {
                self.stale = suboptimal;
                index
            }
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                self.stale = true;
                return Ok(None);
            }
            Err(error) => return Err(error.into()),
        };
        unsafe {
            let device = &self.vulkan.device;
            device.wait_for_fences(&[self.acquired], true, u64::MAX)?;
            device.reset_fences(&[self.acquired])?;
        }
        Ok(Some((index, self.images[index as usize].texture.clone())))
    }

    /// Submits `encoder`, which drew into image `index`, then presents that
    /// image once the drawing finishes.
    pub fn present(
        &mut self,
        gpu: &Gpu,
        mut encoder: wgpu::CommandEncoder,
        index: u32,
    ) -> Result<(), Box<dyn Error>> {
        let image = &self.images[index as usize];
        encoder.transition_resources(
            std::iter::empty(),
            std::iter::once(wgpu::TextureTransition {
                texture: &image.texture,
                selector: None,
                state: wgpu::TextureUses::PRESENT,
            }),
        );
        unsafe { gpu.queue.as_hal::<hal::api::Vulkan>() }
            .ok_or("the compositor queue is not Vulkan")?
            .add_signal_semaphore(image.rendered, None);
        gpu.queue.submit([encoder.finish()]);
        let ids = [self
            .clock
            .as_ref()
            .map_or(0, |clock| clock.presented.load(Ordering::Acquire) + 1)];
        let waits = [image.rendered];
        let swapchains = [self.raw];
        let indices = [index];
        let mut present_id = vk::PresentIdKHR::default().present_ids(&ids);
        let mut info = vk::PresentInfoKHR::default()
            .wait_semaphores(&waits)
            .swapchains(&swapchains)
            .image_indices(&indices);
        if self.clock.is_some() {
            info = info.push_next(&mut present_id);
        }
        match unsafe { self.loader.queue_present(self.vulkan.queue, &info) } {
            Ok(suboptimal) => self.stale |= suboptimal,
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                self.stale = true;
                return Ok(());
            }
            Err(error) => return Err(error.into()),
        }
        if let Some(clock) = &self.clock {
            clock.presented.store(ids[0], Ordering::Release);
        }
        Ok(())
    }
}

impl Drop for Swapchain {
    fn drop(&mut self) {
        let target = self.clock.clone();
        let mut clock = target.as_ref().map(|clock| clock.swapchain.lock());
        if let Some(swapchain) = clock.as_deref_mut() {
            *swapchain = vk::SwapchainKHR::null();
        }
        drop(clock);
        unsafe {
            let _ = self.vulkan.device.device_wait_idle();
            self.release();
            self.loader.destroy_swapchain(self.raw, None);
            self.vulkan.device.destroy_fence(self.acquired, None);
        }
    }
}
