use super::*;
use polymer_renderer::renderer::GlassLens;

const LENS_DESCRIPTOR: u32 = SHADER_OUTPUT_DESCRIPTOR - 1;

/// A copy of the composed back buffer that lenses sample beneath themselves.
pub(in super::super) struct LensSource(ShaderTarget);

impl D3d12Compositor {
    fn lens_source(&mut self) -> Result<ID3D12Resource, Box<dyn Error>> {
        if let Some(LensSource(target)) = &self.lens_source
            && target.extent == self.extent
        {
            return Ok(target.resource.clone());
        }
        self.wait_idle()?;
        let device = self.consumer.device().clone();
        let resource = unsafe {
            ShaderTarget::create(
                &device,
                self.extent,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            )?
        };
        unsafe {
            create_srv(
                &device,
                &self.srv_heap,
                self.srv_stride,
                LENS_DESCRIPTOR,
                &resource,
            );
        }
        self.lens_source = Some(LensSource(ShaderTarget {
            resource: resource.clone(),
            extent: self.extent,
        }));
        Ok(resource)
    }

    fn lens_vertices(&self, lens: &GlassLens) -> [GpuVertex; 6] {
        let [left, top, right, bottom] = lens.rectangle;
        let (width, height) = (right - left, bottom - top);
        let ndc = |x: f32, y: f32| {
            [
                x / self.extent.0 as f32 * 2.0 - 1.0,
                1.0 - y / self.extent.1 as f32 * 2.0,
            ]
        };
        let unit = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        let color = [
            unit(lens.dispersion),
            unit(lens.saturation / 4.0),
            unit(lens.brightness / 2.0),
            unit(lens.opacity),
        ];
        let clip = [width, height, lens.corner_radius, lens.band];
        let vertex = |x: f32, y: f32| GpuVertex {
            position: ndc(left + x, top + y),
            uv: [lens.frost, lens.bend],
            color,
            local: [x, y],
            clip,
        };
        [
            vertex(0.0, 0.0),
            vertex(width, 0.0),
            vertex(width, height),
            vertex(0.0, 0.0),
            vertex(width, height),
            vertex(0.0, height),
        ]
    }

    pub(in super::super) fn draw_lenses(
        &mut self,
        frame_index: usize,
        plan: &CompositingPlan,
    ) -> Result<(), Box<dyn Error>> {
        let source = self.lens_source()?;
        let back = self.backbuffers[frame_index].clone();
        unsafe {
            transition(
                &self.command_list,
                &back,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            );
            transition(
                &self.command_list,
                &source,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                D3D12_RESOURCE_STATE_COPY_DEST,
            );
            self.command_list.CopyResource(&source, &back);
            transition(
                &self.command_list,
                &source,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            );
            transition(
                &self.command_list,
                &back,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
            );
            let rtv = cpu_handle(&self.rtv_heap, self.rtv_stride, frame_index as u32);
            self.command_list
                .OMSetRenderTargets(1, Some(&rtv), false, None);
            self.command_list
                .SetGraphicsRootSignature(&self.root_signature);
            self.command_list
                .SetDescriptorHeaps(&[Some(self.srv_heap.clone())]);
            self.command_list
                .IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            self.command_list.SetPipelineState(&self.lens_pipeline);
        }
        for lens in plan.lenses() {
            let vertices = self.lens_vertices(lens);
            self.draw_vertices(frame_index, LENS_DESCRIPTOR, &vertices, None)?;
        }
        Ok(())
    }
}
