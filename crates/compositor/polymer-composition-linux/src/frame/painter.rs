use crate::gpu::{Batch, Gpu, Vertex};
use vello::wgpu;

/// The pipeline that composites batches into a color target, optionally
/// rounding the target's corners afterwards.
pub(crate) struct Painter {
    pipeline: wgpu::RenderPipeline,
    screen: wgpu::RenderPipeline,
    mask: wgpu::RenderPipeline,
    viewport: wgpu::Buffer,
    viewport_bind: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
}

impl Painter {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let viewport_layout =
            gpu.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("polymer composition viewport"),
                    entries: &[wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    }],
                });
        let viewport = Self::buffer(gpu, wgpu::BufferUsages::UNIFORM, 16);
        let viewport_bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("polymer composition viewport"),
            layout: &viewport_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: viewport.as_entire_binding(),
            }],
        });
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("polymer composition"),
                source: wgpu::ShaderSource::Wgsl(include_str!("composite.wgsl").into()),
            });
        Self {
            pipeline: Self::pipeline(
                gpu,
                &shader,
                &viewport_layout,
                (format, wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            ),
            screen: Self::pipeline(
                gpu,
                &shader,
                &viewport_layout,
                (format, {
                    let screen = wgpu::BlendComponent {
                        src_factor: wgpu::BlendFactor::One,
                        dst_factor: wgpu::BlendFactor::OneMinusSrc,
                        operation: wgpu::BlendOperation::Add,
                    };
                    wgpu::BlendState {
                        color: screen,
                        alpha: screen,
                    }
                }),
            ),
            mask: Self::mask(gpu, &shader, &viewport_layout, format),
            viewport,
            viewport_bind,
            vertices: Self::buffer(gpu, wgpu::BufferUsages::VERTEX, 0),
            indices: Self::buffer(gpu, wgpu::BufferUsages::INDEX, 0),
        }
    }

    fn pipeline(
        gpu: &Gpu,
        shader: &wgpu::ShaderModule,
        viewport: &wgpu::BindGroupLayout,
        (format, blend): (wgpu::TextureFormat, wgpu::BlendState),
    ) -> wgpu::RenderPipeline {
        let layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("polymer composition"),
                bind_group_layouts: &[Some(viewport), Some(&gpu.textures)],
                immediate_size: 0,
            });
        gpu.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("polymer composition"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![
                            0 => Float32x2,
                            1 => Float32x2,
                            2 => Float32x4,
                            3 => Float32,
                        ],
                    })],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
    }

    fn mask(
        gpu: &Gpu,
        shader: &wgpu::ShaderModule,
        viewport: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
    ) -> wgpu::RenderPipeline {
        let layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("polymer composition mask"),
                bind_group_layouts: &[Some(viewport)],
                immediate_size: 0,
            });
        let coverage = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::SrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        gpu.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("polymer composition mask"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_mask"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs_mask"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState {
                            color: coverage,
                            alpha: coverage,
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
    }

    fn buffer(gpu: &Gpu, usage: wgpu::BufferUsages, size: u64) -> wgpu::Buffer {
        gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("polymer composition"),
            size,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn upload(gpu: &Gpu, buffer: &mut wgpu::Buffer, usage: wgpu::BufferUsages, bytes: &[u8]) {
        if buffer.size() < bytes.len() as u64 {
            *buffer = Self::buffer(gpu, usage, (bytes.len() as u64).next_power_of_two());
        }
        if !bytes.is_empty() {
            gpu.queue.write_buffer(buffer, 0, bytes);
        }
    }

    /// Draws `batches` in order over an opaque clear into `view`, a target of
    /// `size` pixels, then rounds its corners to `radius`.
    pub fn draw(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        batches: &[Batch<'_>],
        [width, height]: [u32; 2],
        radius: f32,
    ) {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let mut ranges = Vec::with_capacity(batches.len());
        for batch in batches {
            let base = vertices.len() as u32;
            let start = indices.len() as u32;
            vertices.extend_from_slice(&batch.vertices);
            indices.extend(batch.indices.iter().map(|index| index + base));
            ranges.push(start..indices.len() as u32);
        }
        let size = [width as f32, height as f32, radius, 0.];
        gpu.queue
            .write_buffer(&self.viewport, 0, bytemuck::cast_slice(&size));
        Self::upload(
            gpu,
            &mut self.vertices,
            wgpu::BufferUsages::VERTEX,
            bytemuck::cast_slice(&vertices),
        );
        Self::upload(
            gpu,
            &mut self.indices,
            wgpu::BufferUsages::INDEX,
            bytemuck::cast_slice(&indices),
        );
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("polymer composition"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if !indices.is_empty() {
            pass.set_bind_group(0, &self.viewport_bind, &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        }
        for (batch, range) in batches.iter().zip(ranges) {
            let [x, y, width, height] = batch.scissor;
            if width == 0 || height == 0 || range.is_empty() {
                continue;
            }
            pass.set_pipeline(if batch.screen {
                &self.screen
            } else {
                &self.pipeline
            });
            pass.set_bind_group(1, batch.bind, &[]);
            pass.set_scissor_rect(x, y, width, height);
            pass.draw_indexed(range, 0, 0..1);
        }
        if radius > 0.0 {
            pass.set_scissor_rect(0, 0, width, height);
            pass.set_pipeline(&self.mask);
            pass.set_bind_group(0, &self.viewport_bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}
