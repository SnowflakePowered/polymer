//! Backdrop blur for shell groups: what lies beneath a group is rendered on its own at a
//! quarter of the scene's size, blurred, and drawn back as an image under the group.
use crate::video::Videos;
use anyrender::{Paint, recording::RenderCommand};
use bytemuck::{Pod, Zeroable};
use kurbo::Affine;
use peniko::{Blob, ImageAlphaType, ImageBrush, ImageData, ImageFormat, ImageQuality};
use polymer_banner::BannerTextures;
use polymer_composition::SurfaceLayer;
use std::{collections::HashMap, sync::Arc};
use vello::{
    Renderer,
    wgpu::{self, util::DeviceExt},
};

/// How many times smaller than the scene the backdrop is rendered and blurred.
pub(crate) const REDUCTION: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    step: [i32; 2],
    deviation: f32,
    premultiply: u32,
}

/// Something painted beneath a blurred group, to tell when its backdrop is stale.
#[derive(PartialEq)]
pub(crate) enum Beneath {
    Mips(u64),
    Viewport(u32, u32),
    Blur(f32),
    Chunk(kurbo::Rect, std::sync::Arc<anyrender::Scene>),
    Group(u64, f32, kurbo::Rect, Affine),
    Backdrop(u64, u64, f32),
    End,
    Surface(SurfaceLayer),
}

/// One group's blurred backdrop, what it was blurred from, and the textures it is
/// produced in.
struct Blurred {
    image: ImageData,
    beneath: Vec<Beneath>,
    revision: u64,
    source: wgpu::Texture,
    result: wgpu::Texture,
    scratch: wgpu::Texture,
}

pub(crate) struct Backdrops {
    blur: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    blurred: HashMap<u64, Blurred>,
}

impl Backdrops {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("polymer backdrop"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("polymer backdrop"),
            source: wgpu::ShaderSource::Wgsl(include_str!("backdrop.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("polymer backdrop"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let blur = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("polymer backdrop"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("blur"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            blur,
            layout,
            blurred: HashMap::new(),
        }
    }

    /// The brush that paints `group`'s blurred backdrop over a `width` x `height` scene.
    pub(crate) fn brush(
        &self,
        group: u64,
        (width, height): (u32, u32),
    ) -> Option<(ImageBrush, Affine)> {
        let blurred = self.blurred.get(&group)?;
        let image = &blurred.image;
        let scale = Affine::scale_non_uniform(
            f64::from(width) / f64::from(image.width),
            f64::from(height) / f64::from(image.height),
        );
        Some((
            ImageBrush::new(image.clone()).with_quality(ImageQuality::Medium),
            scale,
        ))
    }

    /// Forgets the backdrops of groups that are no longer blurred.
    pub(crate) fn retain(&mut self, renderer: &mut Renderer, groups: &[u64]) {
        self.blurred.retain(|group, blurred| {
            let keep = groups.contains(group);
            if !keep {
                renderer.override_image(&blurred.image, None);
            }
            keep
        });
    }

    /// The texture to render the scene beneath `group` into, in straight alpha, for a
    /// `width` x `height` scene.
    pub(crate) fn target(
        &mut self,
        device: &wgpu::Device,
        renderer: &mut Renderer,
        group: u64,
        (width, height): (u32, u32),
    ) -> wgpu::TextureView {
        let size = (width.div_ceil(REDUCTION), height.div_ceil(REDUCTION));
        let stale = self
            .blurred
            .get(&group)
            .is_none_or(|blurred| (blurred.image.width, blurred.image.height) != size);
        if stale && let Some(previous) = self.blurred.insert(group, Self::allocate(device, size)) {
            renderer.override_image(&previous.image, None);
        }
        self.blurred[&group].source.create_view(&Default::default())
    }

    pub(crate) fn revision(&self, group: u64) -> Option<u64> {
        self.blurred.get(&group).map(|blurred| blurred.revision)
    }

    pub(crate) fn cached(
        &self,
        group: u64,
        beneath: &[Beneath],
        banners: &BannerTextures,
        videos: &Videos,
    ) -> bool {
        let Some(blurred) = self.blurred.get(&group) else {
            return false;
        };
        blurred.beneath == beneath
            && !beneath.iter().any(|entry| {
                let Beneath::Chunk(_, scene) = entry else {
                    return false;
                };
                scene.commands.iter().any(|command| {
                    matches!(command, RenderCommand::Fill(fill)
                    if matches!(&fill.brush, Paint::Image(brush)
                        if videos.updated(&brush.image) || banners.is_animated(&brush.image)))
                })
            })
    }

    /// Blurs what was rendered into `group`'s target into its backdrop.
    pub(crate) fn blur(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut Renderer,
        group: u64,
        deviation: f32,
        beneath: Vec<Beneath>,
    ) {
        let Some(blurred) = self.blurred.get_mut(&group) else {
            return;
        };
        blurred.beneath = beneath;
        blurred.revision += 1;
        let blurred = &self.blurred[&group];
        let deviation = deviation / REDUCTION as f32;
        let mut encoder = device.create_command_encoder(&Default::default());
        let passes = [
            (&blurred.source, &blurred.scratch, [1, 0], 1),
            (&blurred.scratch, &blurred.result, [0, 1], 0),
        ];
        for (from, to, step, premultiply) in passes {
            let params = Params {
                step,
                deviation,
                premultiply,
            };
            self.pass(device, &mut encoder, from, to, params);
        }
        queue.submit([encoder.finish()]);
        renderer.override_image(
            &blurred.image,
            Some(wgpu::TexelCopyTextureInfoBase {
                texture: blurred.result.clone(),
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            }),
        );
        renderer.mark_override_image_dirty(&blurred.image);
    }

    fn allocate(device: &wgpu::Device, (width, height): (u32, u32)) -> Blurred {
        let texture = |usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("polymer backdrop"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: usage | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        let image = ImageData {
            data: Blob::new(Arc::new([])),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::AlphaPremultiplied,
            width,
            height,
        };
        Blurred {
            image,
            beneath: Vec::new(),
            revision: 0,
            source: texture(wgpu::TextureUsages::STORAGE_BINDING),
            result: texture(wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC),
            scratch: texture(wgpu::TextureUsages::RENDER_ATTACHMENT),
        }
    }

    fn pass(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        from: &wgpu::Texture,
        to: &wgpu::Texture,
        params: Params,
    ) {
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("polymer backdrop"),
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("polymer backdrop"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &from.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
        let view = to.create_view(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("polymer backdrop"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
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
        });
        pass.set_pipeline(&self.blur);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }
}
