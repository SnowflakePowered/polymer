use librashader::presets::ShaderPresetPack;
use librashader::runtime::wgpu::{FilterChain, FilterChainOptions, WgpuOutputView};
use librashader::runtime::{FilterChainParameters as _, Size, Viewport};

use crate::attachment::ShaderInputs;

use super::FORMAT;

pub(super) struct PresetRunner {
    chain: FilterChain,
    frame: usize,
}

impl PresetRunner {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pack: &ShaderPresetPack,
    ) -> Option<Self> {
        FilterChain::load_from_pack(
            pack.clone(),
            device,
            queue,
            Some(&FilterChainOptions::default()),
        )
        .map_err(|error| tracing::warn!(%error, "polymer: loading a shader preset for wgpu failed"))
        .ok()
        .map(|chain| Self { chain, frame: 0 })
    }

    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        inputs: &ShaderInputs,
        input: &wgpu::Texture,
        output: &wgpu::Texture,
    ) {
        for (name, value) in &inputs.parameters {
            self.chain.parameters().set_parameter_value(name, *value);
        }
        if let Some(passes) = inputs.passes {
            self.chain.parameters().set_passes_enabled(passes);
        }
        let size = Size::new(output.width(), output.height());
        let view = output.create_view(&Default::default());
        let viewport = Viewport {
            x: 0.0,
            y: 0.0,
            mvp: None,
            output: WgpuOutputView::new_from_raw(&view, size, FORMAT),
            size,
        };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("polymer shader preset"),
        });
        self.frame += 1;
        if let Err(error) = self
            .chain
            .frame(input, &viewport, &mut encoder, self.frame, None)
        {
            tracing::warn!(%error, "polymer: rendering a shader preset failed");
            return;
        }
        queue.submit([encoder.finish()]);
    }
}
