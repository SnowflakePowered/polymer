use super::{ShaderStage, Texture};
use crate::renderer::MetalCompositor;
use librashader::presets::ShaderPresetPack;
use objc2::runtime::ProtocolObject;
use objc2_metal::*;
use polymer_renderer::renderer::{
    ShaderViewport,
    shader::{ShaderFrame, ShaderProbe},
};
use std::{error::Error, ptr::NonNull};

struct Probe<'a> {
    stage: &'a mut ShaderStage,
    queue: &'a ProtocolObject<dyn MTLCommandQueue>,
    input: Texture,
    output: Texture,
}

impl ShaderStage {
    /// Measures whether a preset places the image inside its viewport itself.
    pub fn probe_viewport(pack: ShaderPresetPack) -> Result<ShaderViewport, String> {
        let device = MTLCreateSystemDefaultDevice().ok_or("Metal device unavailable")?;
        let queue = device.newCommandQueue().ok_or("Metal queue unavailable")?;
        let mut stage = Self::build(&device, pack, ShaderViewport::Content, 0.0)?;
        Probe::new(&mut stage, &queue, ShaderProbe::INPUT, ShaderProbe::OUTPUT)
            .and_then(|mut probe| probe.bounds())
            .map(ShaderProbe::viewport)
            .map_err(|error| error.to_string())
    }
}

impl MetalCompositor {
    /// Where an `element` preset draws the composed surfaces, in drawable pixels.
    pub fn measure_shader_content(&mut self) -> Result<Option<[f32; 4]>, Box<dyn Error>> {
        let Some(stage) = self.shader.as_mut() else {
            return Ok(None);
        };
        let (Some(canvas), Some(output), ShaderViewport::Element) =
            (&stage.canvas, &stage.output, stage.viewport)
        else {
            return Ok(None);
        };
        let canvas = (canvas.width() as u32, canvas.height() as u32);
        let output = (output.width() as u32, output.height() as u32);
        let bounds = Probe::new(stage, &self.queue, canvas, output)?.bounds()?;
        stage.clock.clear_history();
        Ok(ShaderProbe::content(bounds, output))
    }
}

impl<'a> Probe<'a> {
    fn new(
        stage: &'a mut ShaderStage,
        queue: &'a ProtocolObject<dyn MTLCommandQueue>,
        input: (u32, u32),
        output: (u32, u32),
    ) -> Result<Self, Box<dyn Error>> {
        let device = queue.device();
        let input = ShaderStage::target(&mut None, &device, input, MTLStorageMode::Shared)?;
        let output = ShaderStage::target(&mut None, &device, output, MTLStorageMode::Shared)?;
        Ok(Self {
            stage,
            queue,
            input,
            output,
        })
    }

    fn bounds(&mut self) -> Result<Option<[f32; 4]>, Box<dyn Error>> {
        let dark = self.render(false)?;
        let lit = self.render(true)?;
        let output = (self.output.width() as u32, self.output.height() as u32);
        Ok(ShaderProbe::bounds(&dark, &lit, output))
    }

    fn fill(&self, lit: bool) {
        let (width, height) = (self.input.width(), self.input.height());
        let [left, top, right, bottom] = ShaderProbe::inset((width as u32, height as u32));
        let mut pixels = vec![0u8; width * height * 4];
        for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = ((index % width) as u32, (index / width) as u32);
            let inside = lit && (left..right).contains(&x) && (top..bottom).contains(&y);
            *pixel = if inside { [255; 4] } else { [0, 0, 0, 255] };
        }
        unsafe {
            self.input.replaceRegion_mipmapLevel_withBytes_bytesPerRow(
                MTLRegion {
                    origin: MTLOrigin { x: 0, y: 0, z: 0 },
                    size: MTLSize {
                        width,
                        height,
                        depth: 1,
                    },
                },
                0,
                NonNull::new(pixels.as_mut_ptr().cast()).expect("pixels are allocated"),
                width * 4,
            );
        }
    }

    fn render(&mut self, lit: bool) -> Result<Vec<u8>, Box<dyn Error>> {
        self.fill(lit);
        for frame in 0..ShaderProbe::FRAMES {
            let commands = self
                .queue
                .commandBuffer()
                .ok_or("Metal command buffer unavailable")?;
            let timing = ShaderFrame {
                count: ShaderProbe::FIRST_FRAME + frame,
                clear_history: frame == 0,
                frametime_delta: 0,
                frames_per_second: 0.0,
            };
            self.stage
                .frame(&commands, &self.input, &self.output, timing)?;
            commands.commit();
            commands.waitUntilCompleted();
        }
        let (width, height) = (self.output.width(), self.output.height());
        let mut pixels = vec![0u8; width * height * 4];
        unsafe {
            self.output.getBytes_bytesPerRow_fromRegion_mipmapLevel(
                NonNull::new(pixels.as_mut_ptr().cast()).expect("pixels are allocated"),
                width * 4,
                MTLRegion {
                    origin: MTLOrigin { x: 0, y: 0, z: 0 },
                    size: MTLSize {
                        width,
                        height,
                        depth: 1,
                    },
                },
                0,
            );
        }
        Ok(pixels)
    }
}
