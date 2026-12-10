pub(super) fn texture_2d(
    device: &wgpu::Device,
    label: &str,
    width: u32,
    height: u32,
    samples: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

pub(super) struct MsaaTarget {
    label: &'static str,
    pub(super) output: wgpu::Texture,
    output_view: wgpu::TextureView,
    multisampled_view: wgpu::TextureView,
    depth_view: Option<wgpu::TextureView>,
}

impl MsaaTarget {
    pub(super) const SAMPLES: u32 = 4;

    pub(super) fn new(
        device: &wgpu::Device,
        label: &'static str,
        [width, height]: [u32; 2],
        color: wgpu::TextureFormat,
        depth: Option<wgpu::TextureFormat>,
    ) -> Self {
        let output = texture_2d(
            device,
            &format!("{label} output"),
            width,
            height,
            1,
            color,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let multisampled = texture_2d(
            device,
            &format!("{label} multisample"),
            width,
            height,
            Self::SAMPLES,
            color,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let depth = depth.map(|format| {
            texture_2d(
                device,
                &format!("{label} depth"),
                width,
                height,
                Self::SAMPLES,
                format,
                wgpu::TextureUsages::RENDER_ATTACHMENT,
            )
        });
        Self {
            label,
            output_view: output.create_view(&Default::default()),
            multisampled_view: multisampled.create_view(&Default::default()),
            depth_view: depth.map(|depth| depth.create_view(&Default::default())),
            output,
        }
    }

    pub(super) fn begin<'encoder>(
        &self,
        encoder: &'encoder mut wgpu::CommandEncoder,
    ) -> wgpu::RenderPass<'encoder> {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(self.label),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.multisampled_view,
                depth_slice: None,
                resolve_target: Some(&self.output_view),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: self.depth_view.as_ref().map(|view| {
                wgpu::RenderPassDepthStencilAttachment {
                    view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }
}
