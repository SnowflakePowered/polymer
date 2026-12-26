use bytemuck::{Pod, Zeroable};
use polymer_composition::overlay::OverlayState;
use polymer_renderer::egui::EguiImage;
use polymer_statistics::RecorderHandle;
use std::{
    collections::HashMap,
    ops::{Deref, DerefMut},
    sync::LazyLock,
    time::Instant,
};
use vello::wgpu::{self, util::DeviceExt};
use winit::window::Window;

/// The clock the overlay's statistics count with, in nanoseconds.
static START: LazyLock<Instant> = LazyLock::new(Instant::now);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
}

struct Texture {
    bind: wgpu::BindGroup,
    image: EguiImage,
}

/// Prompts and the loading card, painted over the shell.
pub(crate) struct Overlay {
    state: OverlayState,
    textures: HashMap<egui::TextureId, Texture>,
    primitives: Vec<egui::ClippedPrimitive>,
    pixels_per_point: f32,
}

impl Deref for Overlay {
    type Target = OverlayState;
    fn deref(&self) -> &OverlayState {
        &self.state
    }
}

impl DerefMut for Overlay {
    fn deref_mut(&mut self) -> &mut OverlayState {
        &mut self.state
    }
}

impl Overlay {
    pub fn new(window: &Window, recorder: RecorderHandle) -> Self {
        Self {
            state: OverlayState::new(
                window,
                recorder,
                "wgpu/Vulkan",
                "vulkan",
                1_000_000_000,
                || Ok(START.elapsed().as_nanos() as u64),
                false,
            ),
            textures: HashMap::new(),
            primitives: Vec::new(),
            pixels_per_point: 1.,
        }
    }

    /// Runs egui when a repaint is due and keeps its meshes for later frames.
    /// Returns whether the overlay's appearance changed.
    pub fn update(
        &mut self,
        painter: &OverlayPainter,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        window: &Window,
    ) -> bool {
        if self.state.idle() {
            let shown = !self.primitives.is_empty();
            self.primitives.clear();
            return shown;
        }
        let Some(frame) = self.state.prepare(window) else {
            return false;
        };
        for (id, delta) in &frame.output.textures_delta.set {
            let image =
                EguiImage::apply(self.textures.get(id).map(|texture| &texture.image), delta);
            let bind = painter.upload(device, queue, &image);
            self.textures.insert(*id, Texture { bind, image });
        }
        for id in &frame.output.textures_delta.free {
            self.textures.remove(id);
        }
        self.pixels_per_point = frame.output.pixels_per_point;
        self.primitives = frame.primitives;
        true
    }
}

/// Draws an overlay's egui meshes into a window's frame.
pub(crate) struct OverlayPainter {
    pipeline: wgpu::RenderPipeline,
    textures: wgpu::BindGroupLayout,
    viewport: wgpu::Buffer,
    viewport_bind: wgpu::BindGroup,
    sampler: wgpu::Sampler,
}

impl OverlayPainter {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let viewport_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("polymer overlay viewport"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let textures = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("polymer overlay texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let viewport = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("polymer overlay viewport"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let viewport_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("polymer overlay viewport"),
            layout: &viewport_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: viewport.as_entire_binding(),
            }],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("polymer overlay"),
            source: wgpu::ShaderSource::Wgsl(include_str!("overlay.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("polymer overlay"),
            bind_group_layouts: &[Some(&viewport_layout), Some(&textures)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("polymer overlay"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4],
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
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
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("polymer overlay"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline,
            textures,
            viewport,
            viewport_bind,
            sampler,
        }
    }

    fn upload(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        image: &EguiImage,
    ) -> wgpu::BindGroup {
        let [width, height] = image.size.map(|size| size.max(1) as u32);
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("polymer overlay"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            texture.as_image_copy(),
            &image.pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            },
            size,
        );
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("polymer overlay texture"),
            layout: &self.textures,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }

    /// Draws `overlay` over what `view`, `width` by `height` pixels, already holds.
    pub fn draw(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        (width, height): (u32, u32),
        overlay: &Overlay,
    ) {
        let scale = overlay.pixels_per_point;
        let meshes = overlay
            .primitives
            .iter()
            .filter_map(|primitive| match &primitive.primitive {
                egui::epaint::Primitive::Mesh(mesh) => Some((
                    primitive.clip_rect,
                    mesh,
                    overlay.textures.get(&mesh.texture_id)?,
                )),
                egui::epaint::Primitive::Callback(_) => None,
            })
            .collect::<Vec<_>>();
        if meshes.is_empty() {
            return;
        }
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for (_, mesh, _) in &meshes {
            vertices.extend(mesh.vertices.iter().map(|vertex| {
                Vertex {
                    position: [vertex.pos.x * scale, vertex.pos.y * scale],
                    uv: [vertex.uv.x, vertex.uv.y],
                    color: vertex
                        .color
                        .to_array()
                        .map(|channel| f32::from(channel) / 255.),
                }
            }));
            indices.extend_from_slice(&mesh.indices);
        }
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("polymer overlay vertices"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("polymer overlay indices"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        queue.write_buffer(
            &self.viewport,
            0,
            bytemuck::cast_slice(&[width as f32, height as f32, 0., 0.]),
        );
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("polymer overlay"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.viewport_bind, &[]);
        pass.set_vertex_buffer(0, vertex_buffer.slice(..));
        pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        let (mut base_vertex, mut first_index) = (0, 0);
        for (clip, mesh, texture) in meshes {
            let count = mesh.indices.len() as u32;
            let [left, right] = [clip.min.x, clip.max.x]
                .map(|x| (x * scale).round().clamp(0., width as f32) as u32);
            let [top, bottom] = [clip.min.y, clip.max.y]
                .map(|y| (y * scale).round().clamp(0., height as f32) as u32);
            if right > left && bottom > top {
                pass.set_scissor_rect(left, top, right - left, bottom - top);
                pass.set_bind_group(1, &texture.bind, &[]);
                pass.draw_indexed(first_index..first_index + count, base_vertex, 0..1);
            }
            base_vertex += mesh.vertices.len() as i32;
            first_index += count;
        }
    }
}
