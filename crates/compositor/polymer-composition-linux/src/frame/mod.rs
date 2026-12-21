use crate::gpu::{Batch, Gpu, Vertex};
use std::error::Error;
use vello::wgpu;
use winit::dpi::PhysicalSize;

/// The window's swapchain and the pipeline that composites batches into it.
pub(crate) struct FrameRenderer {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    mask: wgpu::RenderPipeline,
    alpha_modes: Vec<wgpu::CompositeAlphaMode>,
    viewport: wgpu::Buffer,
    viewport_bind: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
}

impl FrameRenderer {
    pub fn new(
        gpu: &Gpu,
        surface: wgpu::Surface<'static>,
        size: PhysicalSize<u32>,
    ) -> Result<Self, Box<dyn Error>> {
        let capabilities = surface.get_capabilities(&gpu.adapter);
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or("the window surface is not supported by the adapter")?;
        config.format = capabilities
            .formats
            .iter()
            .copied()
            .find(|format| !format.is_srgb())
            .unwrap_or(config.format);
        config.present_mode = wgpu::PresentMode::Fifo;
        if capabilities
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::Opaque)
        {
            config.alpha_mode = wgpu::CompositeAlphaMode::Opaque;
        }
        surface.configure(&gpu.device, &config);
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
        Ok(Self {
            pipeline: Self::pipeline(gpu, &shader, &viewport_layout, config.format),
            mask: Self::mask(gpu, &shader, &viewport_layout, config.format),
            alpha_modes: capabilities.alpha_modes,
            surface,
            config,
            viewport,
            viewport_bind,
            vertices: Self::buffer(gpu, wgpu::BufferUsages::VERTEX, 0),
            indices: Self::buffer(gpu, wgpu::BufferUsages::INDEX, 0),
        })
    }

    fn pipeline(
        gpu: &Gpu,
        shader: &wgpu::ShaderModule,
        viewport: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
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
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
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

    /// Rounds the window's corners to `radius` physical pixels over a
    /// see-through surface, where the window system composites alpha.
    pub fn set_radius(&mut self, gpu: &Gpu, radius: f32) {
        let mode = match radius > 0.0 {
            true => wgpu::CompositeAlphaMode::PreMultiplied,
            false => wgpu::CompositeAlphaMode::Opaque,
        };
        if self.config.alpha_mode == mode || !self.alpha_modes.contains(&mode) {
            return;
        }
        self.config.alpha_mode = mode;
        self.surface.configure(&gpu.device, &self.config);
    }

    fn buffer(gpu: &Gpu, usage: wgpu::BufferUsages, size: u64) -> wgpu::Buffer {
        gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("polymer composition"),
            size,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    pub fn size(&self) -> PhysicalSize<u32> {
        PhysicalSize::new(self.config.width, self.config.height)
    }

    pub fn resize(&mut self, gpu: &Gpu, size: PhysicalSize<u32>) {
        if size.width == 0 || size.height == 0 || size == self.size() {
            return;
        }
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&gpu.device, &self.config);
    }

    fn upload(gpu: &Gpu, buffer: &mut wgpu::Buffer, usage: wgpu::BufferUsages, bytes: &[u8]) {
        if buffer.size() < bytes.len() as u64 {
            *buffer = Self::buffer(gpu, usage, (bytes.len() as u64).next_power_of_two());
        }
        if !bytes.is_empty() {
            gpu.queue.write_buffer(buffer, 0, bytes);
        }
    }

    fn acquire(&self, gpu: &Gpu) -> Option<wgpu::SurfaceTexture> {
        match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => Some(texture),
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&gpu.device, &self.config);
                None
            }
            _ => None,
        }
    }

    /// Draws `batches` in order over an opaque clear, then rounds the
    /// corners when the surface composites alpha. Returns false when the
    /// swapchain had no image to present.
    pub fn present(&mut self, gpu: &Gpu, batches: &[Batch<'_>], radius: f32) -> bool {
        let Some(frame) = self.acquire(gpu) else {
            return false;
        };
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
        let rounded = self.config.alpha_mode == wgpu::CompositeAlphaMode::PreMultiplied;
        let radius = if rounded { radius } else { 0.0 };
        let size = [
            self.config.width as f32,
            self.config.height as f32,
            radius,
            0.,
        ];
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
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("polymer composition"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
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
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &self.viewport_bind, &[]);
                pass.set_vertex_buffer(0, self.vertices.slice(..));
                pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            }
            for (batch, range) in batches.iter().zip(ranges) {
                let [x, y, width, height] = batch.scissor;
                if width == 0 || height == 0 || range.is_empty() {
                    continue;
                }
                pass.set_bind_group(1, batch.bind, &[]);
                pass.set_scissor_rect(x, y, width, height);
                pass.draw_indexed(range, 0, 0..1);
            }
            if radius > 0.0 {
                let [width, height] = [self.config.width, self.config.height];
                pass.set_scissor_rect(0, 0, width, height);
                pass.set_pipeline(&self.mask);
                pass.set_bind_group(0, &self.viewport_bind, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        gpu.queue.submit([encoder.finish()]);
        gpu.queue.present(frame);
        true
    }
}
