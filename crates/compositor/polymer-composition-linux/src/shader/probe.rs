use super::ShaderStage;
use crate::gpu::{Gpu, Target};
use ash::vk;
use librashader::presets::ShaderPresetPack;
use librashader::runtime::Size;
use librashader::runtime::vk::VulkanImage;
use polymer_renderer::renderer::{
    ShaderViewport,
    shader::{ShaderFrame, ShaderProbe},
};
use std::{
    error::Error,
    pin::pin,
    task::{Context, Poll, Waker},
};

struct Probe<'a> {
    stage: &'a mut ShaderStage,
    input: Target,
    output: Target,
}

impl ShaderStage {
    /// Measures whether a preset places the image inside its viewport itself.
    pub fn probe_viewport(pack: ShaderPresetPack) -> Result<ShaderViewport, String> {
        let gpu = match pin!(Gpu::new()).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(gpu) => gpu.map_err(|error| error.to_string())?,
            Poll::Pending => return Err("the Vulkan adapter is not ready".into()),
        };
        let vulkan = gpu.vulkan().ok_or("the probe device is not Vulkan")?;
        let mut stage = Self::build(vulkan, pack, ShaderViewport::Content, 0.0)?;
        stage.upload().map_err(|error| error.to_string())?;
        Probe::new(&mut stage, &gpu, ShaderProbe::INPUT, ShaderProbe::OUTPUT)
            .and_then(|mut probe| probe.bounds())
            .map(ShaderProbe::viewport)
            .map_err(|error| error.to_string())
    }

    /// Where an `element` preset draws the composed surfaces, in output pixels.
    pub(crate) fn measure(&mut self, gpu: &Gpu) -> Result<Option<[f32; 4]>, Box<dyn Error>> {
        let (Some(input), Some(output), ShaderViewport::Element) = (
            self.input,
            self.output.as_ref().map(|output| output.extent),
            self.viewport,
        ) else {
            return Ok(None);
        };
        let bounds = Probe::new(self, gpu, input, output)?.bounds()?;
        self.clock.clear_history();
        Ok(ShaderProbe::content(bounds, output))
    }
}

impl<'a> Probe<'a> {
    fn new(
        stage: &'a mut ShaderStage,
        gpu: &Gpu,
        input: (u32, u32),
        output: (u32, u32),
    ) -> Result<Self, Box<dyn Error>> {
        let vulkan = stage.vulkan.clone();
        let input = Target::new(gpu, &vulkan, &mut stage.commands, input)?;
        let output = Target::new(gpu, &vulkan, &mut stage.commands, output)?;
        Ok(Self {
            stage,
            input,
            output,
        })
    }

    fn bounds(&mut self) -> Result<Option<[f32; 4]>, Box<dyn Error>> {
        let dark = self.render(false)?;
        let lit = self.render(true)?;
        Ok(ShaderProbe::bounds(&dark, &lit, self.output.extent))
    }

    fn render(&mut self, lit: bool) -> Result<Vec<u8>, Box<dyn Error>> {
        let (width, height) = self.input.extent;
        let [left, top, right, bottom] = ShaderProbe::inset(self.input.extent);
        let mut pixels = vec![0u8; width as usize * height as usize * 4];
        for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (index as u32 % width, index as u32 / width);
            let inside = lit && (left..right).contains(&x) && (top..bottom).contains(&y);
            *pixel = if inside { [255; 4] } else { [0, 0, 0, 255] };
        }
        let layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
        let vulkan = self.stage.vulkan.clone();
        let commands = &mut self.stage.commands;
        vulkan.copy_image(
            commands,
            self.input.image,
            layout,
            self.input.extent,
            Some(&pixels),
        )?;
        let input = VulkanImage {
            image: self.input.image,
            size: Size::new(width, height),
            format: Target::FORMAT,
        };
        for frame in 0..ShaderProbe::FRAMES {
            let timing = ShaderFrame {
                count: ShaderProbe::FIRST_FRAME + frame,
                clear_history: frame == 0,
                frametime_delta: 0,
                frames_per_second: 0.0,
            };
            self.stage
                .frame(&input, (self.output.image, self.output.extent), timing)?;
        }
        let commands = &mut self.stage.commands;
        vulkan.copy_image(
            commands,
            self.output.image,
            layout,
            self.output.extent,
            None,
        )
    }
}
