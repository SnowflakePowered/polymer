use crate::{GlassImages, GlassParams};
use peniko::ImageData;
use std::collections::HashMap;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Placement {
    glass_origin: [f32; 2],
    glass_scale: [f32; 2],
    chunk_origin: [f32; 2],
    chunk_size: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    size: [f32; 2],
    bend: f32,
    dispersion: f32,
    radii: [f32; 4],
    tint: f32,
    rim: f32,
    frost: f32,
    saturation: f32,
    brightness: f32,
    tone: f32,
    lens: f32,
    margin: f32,
}

/// A rasterized chrome chunk painted beneath glass. `view` is the chunk's
/// straight-alpha storage texture, placed at `origin` in viewport pixels.
pub struct GlassBackdrop<'a> {
    pub view: &'a wgpu::TextureView,
    pub origin: [f32; 2],
    pub size: [u32; 2],
}

struct Pipelines {
    composite: wgpu::RenderPipeline,
    composite_layout: wgpu::BindGroupLayout,
    glass: wgpu::RenderPipeline,
    glass_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

impl Pipelines {
    fn new(device: &wgpu::Device) -> Self {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let uniform = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let composite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("polymer glass backdrop bindings"),
            entries: &[
                entry(0, uniform),
                entry(
                    1,
                    wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::ReadOnly,
                        format: FORMAT,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                ),
            ],
        });
        let glass_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("polymer glass bindings"),
            entries: &[
                entry(0, uniform),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    2,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
            ],
        });
        let pipeline = |label, source: &str, layout: &wgpu::BindGroupLayout, blend| {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: FORMAT,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            composite: pipeline(
                "polymer glass backdrop",
                include_str!("composite.wgsl"),
                &composite_layout,
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            ),
            glass: pipeline(
                "polymer glass",
                include_str!("glass.wgsl"),
                &glass_layout,
                None,
            ),
            composite_layout,
            glass_layout,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("polymer glass sampler"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
        }
    }
}

struct GlassTarget {
    image: ImageData,
    margin: f32,
    output: wgpu::Texture,
    output_view: wgpu::TextureView,
    backdrop_view: wgpu::TextureView,
    uniforms: wgpu::Buffer,
    bindings: wgpu::BindGroup,
}

impl GlassTarget {
    fn new(device: &wgpu::Device, pipelines: &Pipelines, image: &ImageData, margin: f32) -> Self {
        let texture = |label, usage, border: u32| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: image.width.max(1) + 2 * border,
                    height: image.height.max(1) + 2 * border,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage,
                view_formats: &[],
            })
        };
        let output = texture(
            "polymer glass output",
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            0,
        );
        let backdrop = texture(
            "polymer glass backdrop",
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            margin as u32,
        );
        let backdrop_view = backdrop.create_view(&Default::default());
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("polymer glass uniforms"),
            size: size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("polymer glass bindings"),
            layout: &pipelines.glass_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&backdrop_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&pipelines.sampler),
                },
            ],
        });
        Self {
            image: image.clone(),
            margin,
            output_view: output.create_view(&Default::default()),
            output,
            backdrop_view,
            uniforms,
            bindings,
        }
    }

    fn pass<'a>(
        encoder: &'a mut wgpu::CommandEncoder,
        view: &'a wgpu::TextureView,
    ) -> wgpu::RenderPass<'a> {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("polymer glass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipelines: &Pipelines,
        params: GlassParams,
        origin: [f32; 2],
        scale: [f32; 2],
        below: &[GlassBackdrop],
    ) {
        let size = [self.image.width as f32, self.image.height as f32];
        queue.write_buffer(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&Uniforms {
                size,
                bend: params.bend,
                dispersion: params.dispersion,
                radii: params.radii,
                tint: params.tint,
                rim: params.rim,
                frost: params.frost,
                saturation: params.saturation,
                brightness: params.brightness,
                tone: params.tone,
                lens: params.lens,
                margin: self.margin,
            }),
        );
        let origin = [
            origin[0] - self.margin * scale[0],
            origin[1] - self.margin * scale[1],
        ];
        let size = [size[0] + 2.0 * self.margin, size[1] + 2.0 * self.margin];
        let extent = [
            origin[0] + size[0] * scale[0],
            origin[1] + size[1] * scale[1],
        ];
        let chunks = below
            .iter()
            .filter(|_| params.refracts)
            .filter(|chunk| {
                chunk.origin[0] < extent[0]
                    && chunk.origin[1] < extent[1]
                    && chunk.origin[0] + chunk.size[0] as f32 > origin[0]
                    && chunk.origin[1] + chunk.size[1] as f32 > origin[1]
            })
            .map(|chunk| {
                let placement = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("polymer glass placement"),
                    size: size_of::<Placement>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                queue.write_buffer(
                    &placement,
                    0,
                    bytemuck::bytes_of(&Placement {
                        glass_origin: origin,
                        glass_scale: scale,
                        chunk_origin: chunk.origin,
                        chunk_size: chunk.size.map(|length| length as f32),
                    }),
                );
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("polymer glass backdrop bindings"),
                    layout: &pipelines.composite_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: placement.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(chunk.view),
                        },
                    ],
                })
            })
            .collect::<Vec<_>>();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("polymer glass"),
        });
        {
            let mut pass = Self::pass(&mut encoder, &self.backdrop_view);
            pass.set_pipeline(&pipelines.composite);
            for bindings in &chunks {
                pass.set_bind_group(0, bindings, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        {
            let mut pass = Self::pass(&mut encoder, &self.output_view);
            pass.set_pipeline(&pipelines.glass);
            pass.set_bind_group(0, &self.bindings, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit([encoder.finish()]);
    }
}

/// Rasterizer-side glass targets, keyed by placeholder blob id.
#[derive(Default)]
pub struct GlassTextures {
    pipelines: Option<Pipelines>,
    rendered: HashMap<u64, GlassTarget>,
}

impl GlassTextures {
    /// Redraws the glass placeholder `image`, whose top left sits at `origin`
    /// in viewport pixels and whose pixels span `scale` viewport pixels, over
    /// the chunks `below` it. The first time, this returns the texture that
    /// should override the placeholder.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        image: &ImageData,
        origin: [f32; 2],
        scale: [f32; 2],
        below: &[GlassBackdrop],
    ) -> Option<wgpu::Texture> {
        let params = GlassImages::params(image)?;
        let pipelines = self.pipelines.get_or_insert_with(|| Pipelines::new(device));
        let id = image.data.id();
        let margin = params.margin();
        let created = self
            .rendered
            .get(&id)
            .is_none_or(|target| target.margin != margin);
        if created {
            self.rendered
                .insert(id, GlassTarget::new(device, pipelines, image, margin));
        }
        let target = self.rendered.get(&id)?;
        target.draw(device, queue, pipelines, params, origin, scale, below);
        created.then(|| target.output.clone())
    }

    /// Forgets placeholders whose widgets were released, returning the images
    /// whose texture overrides must be removed.
    pub fn release_stale(&mut self) -> Vec<ImageData> {
        let stale = self
            .rendered
            .iter()
            .filter(|(_, target)| GlassImages::params(&target.image).is_none())
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        stale
            .into_iter()
            .filter_map(|id| self.rendered.remove(&id))
            .map(|target| target.image)
            .collect()
    }
}
