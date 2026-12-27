use std::{borrow::Cow, collections::HashMap};

use crate::attachment::{ShaderInputs, VertexData};
use crate::reflect::{Attribute, BindingKind, Reflection};
use crate::{ShaderModule, Stage};

use super::FORMAT;

pub(super) struct GlslRunner {
    vertex: wgpu::ShaderModule,
    fragment: wgpu::ShaderModule,
    reflection: Reflection,
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    pipeline: Option<(Vec<u32>, wgpu::RenderPipeline)>,
    uniforms: Option<wgpu::Buffer>,
    sampler: wgpu::Sampler,
}

impl GlslRunner {
    pub fn new(device: &wgpu::Device, module: &ShaderModule) -> Option<Self> {
        let stage = |stage: Stage| {
            let compiled = module.stage(stage)?;
            Some(device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("polymer glsl"),
                source: wgpu::ShaderSource::Naga(Cow::Owned(compiled.module.clone())),
            }))
        };
        let vertex = stage(Stage::Vertex)?;
        let fragment = if module.modules().len() == 1 {
            vertex.clone()
        } else {
            stage(Stage::Fragment)?
        };
        let reflection = module.reflect();
        let visibility = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let entries: Vec<wgpu::BindGroupLayoutEntry> = reflection
            .bindings
            .iter()
            .map(|binding| wgpu::BindGroupLayoutEntry {
                binding: binding.binding,
                visibility,
                ty: match binding.kind {
                    BindingKind::Uniform { .. } => wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    BindingKind::Texture => wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    BindingKind::Sampler => {
                        wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)
                    }
                },
                count: None,
            })
            .collect();
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("polymer glsl"),
            entries: &entries,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("polymer glsl"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let uniforms = reflection
            .bindings
            .iter()
            .find_map(|binding| match binding.kind {
                BindingKind::Uniform { size, .. } => {
                    Some(device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("polymer glsl uniforms"),
                        size: u64::from(size),
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    }))
                }
                _ => None,
            });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("polymer glsl"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Some(Self {
            vertex,
            fragment,
            reflection,
            layout,
            pipeline_layout,
            pipeline: None,
            uniforms,
            sampler,
        })
    }

    fn format(components: u32) -> wgpu::VertexFormat {
        match components {
            1 => wgpu::VertexFormat::Float32,
            2 => wgpu::VertexFormat::Float32x2,
            3 => wgpu::VertexFormat::Float32x3,
            _ => wgpu::VertexFormat::Float32x4,
        }
    }

    fn vertices<'a>(
        &'a self,
        inputs: &'a ShaderInputs,
    ) -> Vec<(&'a Attribute, Cow<'a, VertexData>)> {
        self.reflection
            .attributes
            .iter()
            .map(|attribute| {
                let data = inputs.attributes.get(&attribute.name).map_or_else(
                    || {
                        Cow::Owned(VertexData {
                            values: vec![0.0; 16],
                            components: 4,
                        })
                    },
                    Cow::Borrowed,
                );
                (attribute, data)
            })
            .collect()
    }

    fn pipeline(&mut self, device: &wgpu::Device, components: Vec<u32>) -> &wgpu::RenderPipeline {
        if self
            .pipeline
            .as_ref()
            .is_none_or(|(current, _)| *current != components)
        {
            let attributes: Vec<[wgpu::VertexAttribute; 1]> = self
                .reflection
                .attributes
                .iter()
                .zip(&components)
                .map(|(attribute, components)| {
                    [wgpu::VertexAttribute {
                        format: Self::format(*components),
                        offset: 0,
                        shader_location: attribute.location,
                    }]
                })
                .collect();
            let buffers: Vec<Option<wgpu::VertexBufferLayout>> = attributes
                .iter()
                .zip(&components)
                .map(|(attributes, components)| {
                    Some(wgpu::VertexBufferLayout {
                        array_stride: u64::from(components * 4),
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes,
                    })
                })
                .collect();
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("polymer glsl"),
                layout: Some(&self.pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &self.vertex,
                    entry_point: None,
                    compilation_options: Default::default(),
                    buffers: &buffers,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &self.fragment,
                    entry_point: None,
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: FORMAT,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
            self.pipeline = Some((components, pipeline));
        }
        &self.pipeline.as_ref().expect("pipeline built").1
    }

    fn uniform_bytes(ty: &str, values: &[f32]) -> Vec<u8> {
        let scalar = |value: f32| match ty {
            _ if ty.contains("i32") => (value as i32).to_le_bytes(),
            _ if ty.contains("u32") || ty.contains("bool") => (value as u32).to_le_bytes(),
            _ => value.to_le_bytes(),
        };
        let columns = match ty {
            _ if ty.starts_with("mat3x3") => Some(3),
            _ if ty.starts_with("mat2x2") => Some(2),
            _ => None,
        };
        match columns {
            Some(rows) => values
                .chunks(rows)
                .flat_map(|column| (0..4).map(move |row| column.get(row).copied().unwrap_or(0.0)))
                .flat_map(scalar)
                .collect(),
            None => values.iter().copied().flat_map(scalar).collect(),
        }
    }

    fn write_uniforms(&self, queue: &wgpu::Queue, inputs: &ShaderInputs) {
        let Some(buffer) = &self.uniforms else {
            return;
        };
        let members = self
            .reflection
            .bindings
            .iter()
            .find_map(|binding| match &binding.kind {
                BindingKind::Uniform { members, .. } => Some(members),
                _ => None,
            });
        let mut bytes = vec![0u8; buffer.size() as usize];
        for member in members.into_iter().flatten() {
            let Some(values) = inputs.uniforms.get(&member.name) else {
                continue;
            };
            let data = Self::uniform_bytes(&member.ty, values);
            let start = member.offset as usize;
            let end = (start + data.len()).min(bytes.len());
            bytes[start..end].copy_from_slice(&data[..end - start]);
        }
        queue.write_buffer(buffer, 0, &bytes);
    }

    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        inputs: &ShaderInputs,
        input: &wgpu::Texture,
        samplers: &HashMap<String, wgpu::Texture>,
        output: &wgpu::Texture,
    ) {
        self.write_uniforms(queue, inputs);
        let vertices = self.vertices(inputs);
        let count = vertices
            .iter()
            .map(|(_, data)| data.values.len() as u32 / data.components.max(1))
            .min()
            .unwrap_or(0);
        let buffers: Vec<wgpu::Buffer> = vertices
            .iter()
            .map(|(_, data)| {
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("polymer glsl vertices"),
                    size: (data.values.len() * 4).max(4) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let bytes: Vec<u8> = data
                    .values
                    .iter()
                    .flat_map(|value| value.to_le_bytes())
                    .collect();
                queue.write_buffer(&buffer, 0, &bytes);
                buffer
            })
            .collect();
        let components = vertices
            .iter()
            .map(|(_, data)| data.components.clamp(1, 4))
            .collect();
        let views: Vec<wgpu::TextureView> = self
            .reflection
            .bindings
            .iter()
            .map(|binding| {
                samplers
                    .get(&binding.name)
                    .unwrap_or(input)
                    .create_view(&Default::default())
            })
            .collect();
        let entries: Vec<wgpu::BindGroupEntry> = self
            .reflection
            .bindings
            .iter()
            .zip(&views)
            .filter_map(|(binding, view)| {
                let resource = match binding.kind {
                    BindingKind::Uniform { .. } => self.uniforms.as_ref()?.as_entire_binding(),
                    BindingKind::Texture => wgpu::BindingResource::TextureView(view),
                    BindingKind::Sampler => wgpu::BindingResource::Sampler(&self.sampler),
                };
                Some(wgpu::BindGroupEntry {
                    binding: binding.binding,
                    resource,
                })
            })
            .collect();
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("polymer glsl"),
            layout: &self.layout,
            entries: &entries,
        });
        let pipeline = self.pipeline(device, components).clone();
        let target = output.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("polymer glsl"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("polymer glsl"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            for (slot, buffer) in buffers.iter().enumerate() {
                pass.set_vertex_buffer(slot as u32, buffer.slice(..));
            }
            pass.draw(0..count, 0..1);
        }
        queue.submit([encoder.finish()]);
    }
}
