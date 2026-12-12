mod probe;

use super::{MetalCompositor, MetalRenderPass, MetalVertex};
use librashader::presets::ShaderPresetPack;
use librashader::runtime::mtl::{
    FilterChain, FilterChainOptions, FrameOptions, error::FilterChainError,
};
use librashader::runtime::{FilterChainParameters, Size, Viewport};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_metal::*;
use polymer_renderer::renderer::{
    CompositingPlan, ShaderViewport,
    shader::{ShaderCanvas, ShaderClock, ShaderFrame},
};
use std::error::Error;

type Texture = Retained<ProtocolObject<dyn MTLTexture>>;
type ShadedOutput = Option<(Texture, [f32; 4])>;

/// A librashader filter chain applied to everything a compositor composes.
pub struct ShaderStage {
    chain: FilterChain,
    viewport: ShaderViewport,
    aspect_ratio: f32,
    clock: ShaderClock,
    canvas: Option<Texture>,
    output: Option<Texture>,
}

// SAFETY: Metal devices, textures and buffers may move between threads; the
// stage is owned and encoded by one thread at a time.
unsafe impl Send for ShaderStage {}

impl ShaderStage {
    /// Compiles a preset for `device`, blocking until its lookup textures are uploaded.
    pub fn build(
        device: &ProtocolObject<dyn MTLDevice>,
        pack: ShaderPresetPack,
        viewport: ShaderViewport,
        aspect_ratio: f32,
    ) -> Result<Self, String> {
        let queue = device.newCommandQueue().ok_or("Metal queue unavailable")?;
        let chain = FilterChain::load_from_pack(pack, &queue, Some(&FilterChainOptions::default()))
            .map_err(|error| error.to_string())?;
        Ok(Self {
            chain,
            viewport,
            aspect_ratio,
            clock: ShaderClock::default(),
            canvas: None,
            output: None,
        })
    }

    pub fn set_parameter(&self, name: &str, value: f32) {
        self.chain.parameters().set_parameter_value(name, value);
    }

    pub fn set_passes_enabled(&self, count: usize) {
        self.chain.parameters().set_passes_enabled(count);
    }

    pub fn settling(&self) -> bool {
        self.clock.settling()
    }

    fn target(
        slot: &mut Option<Texture>,
        device: &ProtocolObject<dyn MTLDevice>,
        extent: (u32, u32),
        storage: MTLStorageMode,
    ) -> Result<Texture, Box<dyn Error>> {
        if let Some(texture) = slot.as_ref().filter(|texture| {
            (texture.width(), texture.height()) == (extent.0 as usize, extent.1 as usize)
        }) {
            return Ok(texture.clone());
        }
        let description = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::BGRA8Unorm,
                extent.0 as usize,
                extent.1 as usize,
                false,
            )
        };
        description.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
        description.setStorageMode(storage);
        let texture = device
            .newTextureWithDescriptor(&description)
            .ok_or("Metal shader target allocation failed")?;
        *slot = Some(texture.clone());
        Ok(texture)
    }

    fn frame(
        &mut self,
        commands: &ProtocolObject<dyn MTLCommandBuffer>,
        input: &ProtocolObject<dyn MTLTexture>,
        output: &ProtocolObject<dyn MTLTexture>,
        frame: ShaderFrame,
    ) -> Result<(), Box<dyn Error>> {
        let size = Size::new(output.width() as u32, output.height() as u32);
        let viewport = Viewport {
            x: 0.0,
            y: 0.0,
            mvp: None,
            output,
            size,
        };
        let options = |clear_history| FrameOptions {
            clear_history,
            aspect_ratio: self.aspect_ratio,
            frametime_delta: frame.frametime_delta,
            frames_per_second: frame.frames_per_second,
            ..Default::default()
        };
        let first = options(frame.clear_history);
        match self
            .chain
            .frame(input, &viewport, commands, frame.count, Some(&first))
        {
            Err(FilterChainError::FailedToCreateCommandBuffer) if frame.clear_history => {
                let retry = options(false);
                self.chain
                    .frame(input, &viewport, commands, frame.count, Some(&retry))?;
            }
            result => result?,
        }
        Ok(())
    }
}

impl MetalCompositor {
    /// Replaces the filter chain; frames already encoded keep the old chain alive.
    pub fn set_shader(&mut self, shader: Option<ShaderStage>) {
        self.shader = shader;
    }

    pub fn shader(&self) -> Option<&ShaderStage> {
        self.shader.as_ref()
    }

    /// Native pixels per composed pixel of the densest stream.
    fn native_scale(&self, plan: &CompositingPlan) -> f32 {
        plan.placements()
            .filter_map(|placement| {
                let surface = self.surfaces.get(&placement.connection)?;
                let image = polymer_renderer::renderer::image_extent(
                    surface.imported.stream.width,
                    surface.imported.stream.height,
                    surface.quarter_turns,
                );
                let [left, top, right, bottom] = placement.content.destination;
                let [u0, v0, u1, v1] = placement.content.source;
                let horizontal = (u1 - u0) * image.width as f32 / (right - left).max(1.0);
                let vertical = (v1 - v0) * image.height as f32 / (bottom - top).max(1.0);
                Some(horizontal.max(vertical))
            })
            .reduce(f32::max)
            .unwrap_or(1.0)
    }

    /// Composes the plan into the shader's canvas and runs the chain into its
    /// output, returning the output and where it belongs in the drawable.
    pub(super) fn draw_shaded(
        &mut self,
        plan: &CompositingPlan,
        commands: &ProtocolObject<dyn MTLCommandBuffer>,
        carried: bool,
    ) -> Result<ShadedOutput, Box<dyn Error>> {
        let Some(mut stage) = self.shader.take() else {
            return Ok(None);
        };
        let result = self.draw_through(&mut stage, plan, commands, carried);
        self.shader = Some(stage);
        result
    }

    fn draw_through(
        &self,
        stage: &mut ShaderStage,
        plan: &CompositingPlan,
        commands: &ProtocolObject<dyn MTLCommandBuffer>,
        carried: bool,
    ) -> Result<ShadedOutput, Box<dyn Error>> {
        let extent = (self.extent.width, self.extent.height);
        let Some(canvas) = ShaderCanvas::new(plan, self.native_scale(plan), extent, stage.viewport)
        else {
            return Ok(None);
        };
        let input = ShaderStage::target(
            &mut stage.canvas,
            &self.device,
            canvas.canvas,
            MTLStorageMode::Private,
        )?;
        let output = ShaderStage::target(
            &mut stage.output,
            &self.device,
            canvas.output,
            MTLStorageMode::Private,
        )?;
        self.encode_into(&input, &canvas.plan, [0.0, 0.0, 0.0, 1.0], commands, |_| {
            Ok(())
        })?;
        let timing = stage.clock.advance(carried);
        stage.frame(commands, &input, &output, timing)?;
        Ok(Some((output, canvas.viewport)))
    }

    pub(super) fn draw_output(
        pass: &MetalRenderPass<'_>,
        output: &ProtocolObject<dyn MTLTexture>,
        [left, top, right, bottom]: [f32; 4],
    ) -> Result<(), Box<dyn Error>> {
        let positions = [[left, top], [right, top], [right, bottom], [left, bottom]];
        let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let vertices = std::array::from_fn::<_, 4, _>(|index| MetalVertex {
            position: positions[index],
            uv: uv[index],
            color: [1.0; 4],
            local: [positions[index][0] - left, positions[index][1] - top],
            clip: [right - left, bottom - top, 0.0, 0.0],
            premultiply: 0.0,
        });
        pass.draw(
            &vertices,
            &[0, 1, 2, 0, 2, 3],
            output,
            MTLScissorRect {
                x: 0,
                y: 0,
                width: pass.extent[0] as usize,
                height: pass.extent[1] as usize,
            },
        )?;
        Ok(())
    }
}
