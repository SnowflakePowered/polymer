use super::gpu::{Gpu, GpuResult, Imported};
use ash::vk;
use librashader::presets::ShaderPresetPack;
use librashader::runtime::vk::{FilterChain, FilterChainOptions, FrameOptions};
use librashader::runtime::{FilterChainParameters, Viewport};
use ndk::hardware_buffer::{
    HardwareBuffer, HardwareBufferDesc, HardwareBufferRef, HardwareBufferUsage,
};
use ndk::hardware_buffer_format::HardwareBufferFormat;
use polymer_renderer::renderer::{
    ShaderViewport,
    shader::{ShaderClock, ShaderFrame, ShaderProbe},
};
use std::{ptr::NonNull, sync::Arc};

/// A librashader filter chain applied to everything a presenter composes.
pub struct ShaderStage {
    chain: FilterChain,
    pub(crate) viewport: ShaderViewport,
    aspect_ratio: f32,
    pub(crate) clock: ShaderClock,
}

// SAFETY: the chain's Vulkan handles may move between threads; one thread
// records with the stage at a time.
unsafe impl Send for ShaderStage {}

impl ShaderStage {
    /// Compiles a preset for the shading device, blocking until its lookup
    /// textures are uploaded.
    pub(crate) fn build(
        gpu: &Gpu,
        pack: ShaderPresetPack,
        viewport: ShaderViewport,
        aspect_ratio: f32,
    ) -> Result<Self, String> {
        let objects = (
            gpu.physical,
            gpu.instance.clone(),
            gpu.device.clone(),
            gpu.queue(),
        );
        let chain = unsafe {
            gpu.run(|command| {
                Ok(FilterChain::load_from_pack_deferred(
                    pack,
                    objects,
                    command,
                    Some(&FilterChainOptions::default()),
                )?)
            })
        }
        .map_err(|error| error.to_string())?;
        Ok(Self {
            chain,
            viewport,
            aspect_ratio,
            clock: ShaderClock::default(),
        })
    }

    /// Measures whether a preset places the image inside its viewport itself.
    pub fn probe_viewport(pack: ShaderPresetPack) -> Result<ShaderViewport, String> {
        let gpu = Gpu::shared()?;
        let mut stage = Self::build(&gpu, pack, ShaderViewport::Content, 0.0)?;
        Probe::new(&gpu, ShaderProbe::INPUT, ShaderProbe::OUTPUT)
            .and_then(|probe| probe.bounds(&gpu, &mut stage))
            .map(ShaderProbe::viewport)
            .map_err(|error| error.to_string())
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

    /// Records the chain reading `input`, in `SHADER_READ_ONLY_OPTIMAL`, into
    /// `output`, which is left in `COLOR_ATTACHMENT_OPTIMAL`.
    pub(crate) unsafe fn frame(
        &mut self,
        command: vk::CommandBuffer,
        input: &Imported,
        output: &Imported,
        frame: ShaderFrame,
    ) -> GpuResult<()> {
        let output = output.input();
        let size = output.size;
        let viewport = Viewport {
            x: 0.0,
            y: 0.0,
            mvp: None,
            output,
            size,
        };
        let options = FrameOptions {
            clear_history: frame.clear_history,
            aspect_ratio: self.aspect_ratio,
            frametime_delta: frame.frametime_delta,
            frames_per_second: frame.frames_per_second,
            ..Default::default()
        };
        unsafe {
            self.chain.frame(
                &input.input(),
                &viewport,
                command,
                frame.count,
                Some(&options),
            )?
        };
        Ok(())
    }

    /// Where an `element` preset draws a `canvas`-sized input into `output`,
    /// in output pixels.
    pub(crate) fn measure(
        &mut self,
        gpu: &Arc<Gpu>,
        canvas: (u32, u32),
        output: (u32, u32),
    ) -> GpuResult<Option<[f32; 4]>> {
        if self.viewport != ShaderViewport::Element {
            return Ok(None);
        }
        let bounds = Probe::new(gpu, canvas, output)?.bounds(gpu, self)?;
        self.clock.clear_history();
        Ok(ShaderProbe::content(bounds, output))
    }
}

/// A CPU-written input and CPU-read output the probe runs a chain between.
struct Probe {
    input: (HardwareBufferRef, Imported),
    output: (HardwareBufferRef, Imported),
}

impl Probe {
    fn new(gpu: &Arc<Gpu>, input: (u32, u32), output: (u32, u32)) -> GpuResult<Self> {
        let buffer = |(width, height): (u32, u32),
                      usage,
                      image|
         -> GpuResult<(HardwareBufferRef, Imported)> {
            let buffer = HardwareBuffer::allocate(HardwareBufferDesc {
                width,
                height,
                layers: 1,
                format: HardwareBufferFormat::R8G8B8A8_UNORM,
                usage,
                stride: 0,
            })?;
            let imported = unsafe {
                gpu.import(
                    NonNull::new(buffer.as_ptr().cast()).ok_or("no buffer")?,
                    image,
                )?
            };
            Ok((buffer, imported))
        };
        Ok(Self {
            input: buffer(
                input,
                HardwareBufferUsage::CPU_WRITE_OFTEN | HardwareBufferUsage::GPU_SAMPLED_IMAGE,
                vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_SRC,
            )?,
            output: buffer(
                output,
                HardwareBufferUsage::CPU_READ_OFTEN | HardwareBufferUsage::GPU_COLOR_OUTPUT,
                vk::ImageUsageFlags::COLOR_ATTACHMENT,
            )?,
        })
    }

    fn bounds(&self, gpu: &Gpu, stage: &mut ShaderStage) -> GpuResult<Option<[f32; 4]>> {
        let dark = self.render(gpu, stage, false)?;
        let lit = self.render(gpu, stage, true)?;
        Ok(ShaderProbe::bounds(&dark, &lit, self.output.1.size))
    }

    fn render(&self, gpu: &Gpu, stage: &mut ShaderStage, lit: bool) -> GpuResult<Vec<u8>> {
        let (buffer, input) = &self.input;
        let (width, height) = input.size;
        let stride = buffer.describe().stride as usize;
        let [left, top, right, bottom] = ShaderProbe::inset(input.size);
        let pixels = buffer
            .lock(HardwareBufferUsage::CPU_WRITE_OFTEN, None, None)?
            .cast::<[u8; 4]>();
        for y in 0..height {
            for x in 0..width {
                let inside = lit && (left..right).contains(&x) && (top..bottom).contains(&y);
                let pixel = if inside { [255; 4] } else { [0, 0, 0, 255] };
                unsafe { pixels.add(y as usize * stride + x as usize).write(pixel) };
            }
        }
        buffer.unlock()?;
        let output = &self.output.1;
        for frame in 0..ShaderProbe::FRAMES {
            let timing = ShaderFrame {
                count: ShaderProbe::FIRST_FRAME + frame,
                clear_history: frame == 0,
                frametime_delta: 0,
                frames_per_second: 0.0,
            };
            unsafe {
                gpu.run(|command| {
                    gpu.acquire(
                        command,
                        input.image,
                        (
                            vk::ImageLayout::GENERAL,
                            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                        ),
                        vk::AccessFlags::SHADER_READ,
                        vk::PipelineStageFlags::FRAGMENT_SHADER,
                    );
                    gpu.acquire(
                        command,
                        output.image,
                        (
                            vk::ImageLayout::UNDEFINED,
                            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                        ),
                        vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                        vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                    );
                    stage.frame(command, input, output, timing)?;
                    gpu.release(
                        command,
                        output.image,
                        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                        vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                        vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                    );
                    gpu.release(
                        command,
                        input.image,
                        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                        vk::AccessFlags::SHADER_READ,
                        vk::PipelineStageFlags::FRAGMENT_SHADER,
                    );
                    Ok(())
                })?
            };
        }
        let buffer = &self.output.0;
        let (width, height) = output.size;
        let stride = buffer.describe().stride as usize;
        let rows = buffer
            .lock(HardwareBufferUsage::CPU_READ_OFTEN, None, None)?
            .cast::<u8>();
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height as usize {
            let row =
                unsafe { std::slice::from_raw_parts(rows.add(y * stride * 4), width as usize * 4) };
            pixels.extend_from_slice(row);
        }
        buffer.unlock()?;
        Ok(pixels)
    }
}
