mod probe;
mod shading;

pub(crate) use shading::Shading;

use crate::frame::Painter;
use crate::gpu::{Batch, Commands, Gpu, Target, Vulkan};
use ash::vk;
use librashader::presets::ShaderPresetPack;
use librashader::runtime::vk::{FilterChain, FilterChainOptions, FrameOptions, VulkanImage};
use librashader::runtime::{FilterChainParameters, Size, Viewport};
use polymer_renderer::renderer::{
    ShaderViewport,
    shader::{ShaderClock, ShaderFrame},
};
use std::error::Error;
use vello::wgpu;

const FRAMES_IN_FLIGHT: u32 = 3;

/// What a chain reads: a captured image as it is, or the stitched canvas
/// these batches paint.
pub(crate) enum ShaderInput<'a> {
    Image(VulkanImage),
    Canvas(Vec<Batch<'a>>, (u32, u32)),
}

/// A librashader filter chain recorded on the compositor's Vulkan queue,
/// between the frame latch and the composite that samples its output.
pub struct ShaderStage {
    commands: Commands,
    chain: FilterChain,
    vulkan: Vulkan,
    viewport: ShaderViewport,
    aspect_ratio: f32,
    clock: ShaderClock,
    painter: Option<Painter>,
    canvas: Option<Target>,
    output: Option<Target>,
    input: Option<(u32, u32)>,
}

impl ShaderStage {
    /// Compiles a preset for the compositor's device, recording its lookup
    /// texture uploads for `upload` to submit on the compositor's thread.
    pub(crate) fn build(
        vulkan: Vulkan,
        pack: ShaderPresetPack,
        viewport: ShaderViewport,
        aspect_ratio: f32,
    ) -> Result<Self, String> {
        let commands =
            Commands::new(&vulkan, FRAMES_IN_FLIGHT).map_err(|error| error.to_string())?;
        let command = commands.begin().map_err(|error| error.to_string())?;
        let objects = (
            vulkan.physical_device,
            vulkan.instance.clone(),
            vulkan.device.clone(),
            vulkan.queue,
        );
        let options = FilterChainOptions {
            frames_in_flight: FRAMES_IN_FLIGHT,
            ..Default::default()
        };
        let chain = unsafe {
            FilterChain::load_from_pack_deferred(pack, objects, command, Some(&options))
                .map_err(|error| error.to_string())?
        };
        Ok(Self {
            commands,
            chain,
            vulkan,
            viewport,
            aspect_ratio,
            clock: ShaderClock::default(),
            painter: None,
            canvas: None,
            output: None,
            input: None,
        })
    }

    pub(crate) fn upload(&mut self) -> Result<(), vk::Result> {
        self.commands.submit(&[])
    }

    pub(crate) fn set_parameter(&self, name: &str, value: f32) {
        self.chain.parameters().set_parameter_value(name, value);
    }

    pub(crate) fn set_passes_enabled(&self, count: usize) {
        self.chain.parameters().set_passes_enabled(count);
    }

    pub(crate) fn settling(&self) -> bool {
        self.clock.settling()
    }

    pub(crate) fn viewport(&self) -> ShaderViewport {
        self.viewport
    }

    pub(crate) fn output(&self) -> Option<&Target> {
        self.output.as_ref()
    }

    fn target(
        &mut self,
        gpu: &Gpu,
        canvas: bool,
        extent: (u32, u32),
    ) -> Result<Target, Box<dyn Error>> {
        let slot = if canvas {
            &mut self.canvas
        } else {
            &mut self.output
        };
        match slot.take() {
            Some(target) if target.extent == extent => Ok(target),
            stale => {
                if stale.is_some() {
                    self.commands.wait()?;
                }
                Target::new(gpu, &self.vulkan, &mut self.commands, extent)
            }
        }
    }

    /// Paints the canvas batches and leaves the canvas readable by the chain.
    fn paint(
        &mut self,
        gpu: &Gpu,
        batches: &[Batch<'_>],
        extent: (u32, u32),
    ) -> Result<VulkanImage, Box<dyn Error>> {
        let canvas = self.target(gpu, true, extent)?;
        let painter = self
            .painter
            .get_or_insert_with(|| Painter::new(gpu, wgpu::TextureFormat::Rgba8Unorm));
        let view = canvas.texture.create_view(&Default::default());
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        painter.draw(gpu, &mut encoder, &view, batches, [extent.0, extent.1], 0.0);
        encoder.transition_resources(
            std::iter::empty(),
            std::iter::once(wgpu::TextureTransition {
                texture: &canvas.texture,
                selector: None,
                state: wgpu::TextureUses::RESOURCE,
            }),
        );
        gpu.queue.submit([encoder.finish()]);
        let image = VulkanImage {
            image: canvas.image,
            size: Size::new(extent.0, extent.1),
            format: Target::FORMAT,
        };
        self.canvas = Some(canvas);
        Ok(image)
    }

    /// Runs the chain over `input` into an output of `extent` pixels.
    pub(crate) fn render(
        &mut self,
        gpu: &Gpu,
        input: ShaderInput<'_>,
        extent: (u32, u32),
        carried: bool,
    ) -> Result<(), Box<dyn Error>> {
        let input = match input {
            ShaderInput::Image(image) => image,
            ShaderInput::Canvas(batches, size) => self.paint(gpu, &batches, size)?,
        };
        let output = self.target(gpu, false, extent)?;
        let timing = self.clock.advance(carried);
        let result = self.frame(&input, (output.image, output.extent), timing);
        self.output = Some(output);
        self.input = Some((input.size.width, input.size.height));
        result
    }

    fn frame(
        &mut self,
        input: &VulkanImage,
        (image, (width, height)): (vk::Image, (u32, u32)),
        timing: ShaderFrame,
    ) -> Result<(), Box<dyn Error>> {
        let command = self.commands.begin()?;
        self.vulkan.transition(
            command,
            image,
            vk::ImageLayout::UNDEFINED,
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
        );
        let size = Size::new(width, height);
        let viewport = Viewport {
            x: 0.0,
            y: 0.0,
            mvp: None,
            output: VulkanImage {
                image,
                size,
                format: Target::FORMAT,
            },
            size,
        };
        let options = FrameOptions {
            clear_history: timing.clear_history,
            aspect_ratio: self.aspect_ratio,
            frametime_delta: timing.frametime_delta,
            frames_per_second: timing.frames_per_second,
            ..Default::default()
        };
        unsafe {
            self.chain
                .frame(input, &viewport, command, timing.count, Some(&options))?;
        }
        self.vulkan.transition(
            command,
            image,
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        );
        self.commands.submit(&[])?;
        Ok(())
    }
}
