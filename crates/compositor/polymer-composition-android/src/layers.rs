//! Root groups that move on their own, each rasterized into a texture of its own and
//! composited moved, over planes holding the content between them that are redrawn only
//! where they change.
use crate::damage::Damage;
use bytemuck::{Pod, Zeroable};
use anyrender::{Paint, recording::RenderCommand};
use kurbo::{Affine, Point, Rect, Shape};
use peniko::ImageData;
use polymer_banner::BannerImages;
use polymer_composition::{
    CompositionScene, RasterChunkId, ShellCompositionGroup, ShellRasterChunk, window_of,
};
use std::collections::HashMap;
use vello::wgpu::{self, util::DeviceExt};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    opacity: f32,
    straight: f32,
}

/// An item of the root's paint order.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Root {
    Chunk(RasterChunkId),
    Group(u64),
}

/// One step of the root's paint order: the content between two groups drawn on their
/// own, or one of those groups, painted in its own space.
pub(crate) enum Step {
    Plane(CompositionScene),
    Group(ShellCompositionGroup, CompositionScene, Option<Direct>),
}

/// A root group that is one banner: its `image`, the `shape` it fills, the transform from
/// the shape's space to the group's, and from the shape's space to the image's
/// normalized coordinates.
pub(crate) struct Direct {
    pub(crate) image: ImageData,
    shape: Rect,
    transform: Affine,
    uv: Affine,
}

/// Where a composited texture comes from: a plane, a rasterized group, or a banner's
/// texture with the part of its space it fills and the mapping to its coordinates.
pub(crate) enum Source {
    Plane(usize),
    Group(u64),
    Banner(wgpu::BindGroup, Rect, Affine),
}

impl Direct {
    /// The source composited for this banner bound as `bind`, and the transform from its
    /// space to the group's.
    pub(crate) fn source(&self, bind: wgpu::BindGroup) -> (Source, Affine) {
        (Source::Banner(bind, self.shape, self.uv), self.transform)
    }
}

/// A texture vello renders or copies into, and its binding for the composite.
pub(crate) struct Target {
    pub(crate) texture: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
    bind: wgpu::BindGroup,
}

/// A plane as last drawn.
#[derive(Default)]
pub(crate) struct Plane {
    pub(crate) damage: Damage,
    pub(crate) target: Option<Target>,
}

/// What a group drawn on its own was last rasterized from, for telling when it is stale.
#[derive(PartialEq)]
struct Content {
    chunks: Vec<(RasterChunkId, Rect, i32, Option<u64>, anyrender::Scene)>,
    groups: Vec<ShellCompositionGroup>,
}

struct Rasterized {
    target: Target,
    region: Rect,
    content: Content,
}

pub(crate) struct Layers {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    pub(crate) planes: Vec<Plane>,
    groups: HashMap<u64, Rasterized>,
}

const SHADER: &str = r#"
struct Vertex { @location(0) position: vec2f, @location(1) uv: vec2f, @location(2) opacity: f32, @location(3) straight: f32 }
struct Varying { @builtin(position) position: vec4f, @location(0) uv: vec2f, @location(1) opacity: f32, @location(2) straight: f32 }
@group(0) @binding(0) var image: texture_2d<f32>;

@vertex fn vertex(vertex: Vertex) -> Varying {
    return Varying(vec4f(vertex.position, 0., 1.), vertex.uv, vertex.opacity, vertex.straight);
}

fn texel(at: vec2i, straight: f32) -> vec4f {
    let size = vec2i(textureDimensions(image));
    if any(at < vec2i(0)) || any(at >= size) {
        return vec4f(0.);
    }
    let color = textureLoad(image, at, 0);
    return vec4f(color.rgb * mix(1., color.a, straight), color.a);
}

@fragment fn fragment(shaded: Varying) -> @location(0) vec4f {
    let at = shaded.uv * vec2f(textureDimensions(image)) - 0.5;
    let base = vec2i(floor(at));
    let weight = fract(at);
    let straight = shaded.straight;
    let top = mix(texel(base, straight), texel(base + vec2i(1, 0), straight), weight.x);
    let bottom = mix(texel(base + vec2i(0, 1), straight), texel(base + vec2i(1, 1), straight), weight.x);
    return mix(top, bottom, weight.y) * shaded.opacity;
}
"#;

impl Layers {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("polymer layer"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("polymer layer"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("polymer layer"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let over = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("polymer layer"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32, 3 => Float32],
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState {
                        color: over,
                        alpha: over,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline,
            layout,
            planes: Vec::new(),
            groups: HashMap::new(),
        }
    }

    /// The banner `chunks` and `groups`, a root group's content, consist of, drawn
    /// unclipped and unmoved within the group.
    fn direct(chunks: &[ShellRasterChunk], groups: &[ShellCompositionGroup]) -> Option<Direct> {
        let [chunk] = chunks else {
            return None;
        };
        if groups
            .iter()
            .any(|group| group.parent.is_some() && group.transform != Affine::IDENTITY)
        {
            return None;
        }
        let mut fills = chunk.scene.commands.iter().filter_map(|command| match command {
            RenderCommand::Fill(fill) => Some(Some(fill)),
            RenderCommand::PushClipLayer(_) | RenderCommand::PopLayer => None,
            _ => Some(None),
        });
        let (Some(Some(fill)), None) = (fills.next(), fills.next()) else {
            return None;
        };
        let Paint::Image(brush) = &fill.brush else {
            return None;
        };
        let shape = fill.shape.bounding_box();
        let drawn = fill.transform.transform_rect_bbox(shape);
        let clipped = chunk.scene.commands.iter().any(|command| {
            matches!(command, RenderCommand::PushClipLayer(clip)
                if !clip.transform.transform_rect_bbox(clip.clip.bounding_box()).inflate(0.5, 0.5).contains_rect(drawn))
        });
        let rectangular = (fill.shape.area().abs() - shape.area()).abs() < 1e-3;
        if clipped || !rectangular || !BannerImages::is_placeholder(&brush.image) {
            return None;
        }
        let image = brush.image.clone();
        let size = Affine::scale_non_uniform(1. / f64::from(image.width), 1. / f64::from(image.height));
        Some(Direct {
            uv: size * fill.brush_transform.unwrap_or_default().inverse(),
            transform: Affine::translate(chunk.bounds.origin().to_vec2()) * fill.transform,
            shape,
            image,
        })
    }

    /// Splits `scene` at the root groups drawn on their own, or gives `None` when it has
    /// none. A root group is when it moves or is a banner.
    pub(crate) fn steps(scene: &CompositionScene) -> Option<Vec<Step>> {
        let groups = scene
            .composition_groups
            .iter()
            .filter(|group| window_of(group.id) == 0)
            .collect::<Vec<_>>();
        let parents = groups
            .iter()
            .map(|group| (group.id, group.parent))
            .collect::<HashMap<_, _>>();
        let root_of = |group: u64| {
            std::iter::successors(Some(group), |group| parents.get(group).copied().flatten())
                .last()
                .unwrap_or(group)
        };
        let mut subtrees = HashMap::<Root, (Vec<ShellRasterChunk>, Vec<ShellCompositionGroup>)>::new();
        let mut roots = Vec::new();
        for chunk in scene.raster_chunks.iter().filter(|chunk| chunk.id.window() == 0) {
            let root = chunk.group.map_or(Root::Chunk(chunk.id), |group| Root::Group(root_of(group)));
            if chunk.group.is_none() {
                roots.push((chunk.z_order, root));
            }
            subtrees.entry(root).or_default().0.push(chunk.clone());
        }
        for group in groups {
            if group.parent.is_none() {
                roots.push((group.z_order, Root::Group(group.id)));
            }
            subtrees
                .entry(Root::Group(root_of(group.id)))
                .or_default()
                .1
                .push(group.clone());
        }
        roots.sort_by_key(|(z_order, _)| *z_order);
        let scene_of = |(raster_chunks, composition_groups)| CompositionScene {
            revision: scene.revision,
            raster_chunks,
            composition_groups,
            width: scene.width,
            height: scene.height,
            mip_generation: scene.mip_generation,
            captures: Vec::new(),
        };
        let mut steps = Vec::new();
        let mut plane = (Vec::new(), Vec::new());
        for (_, root) in roots {
            let Some((chunks, mut groups)) = subtrees.remove(&root) else {
                continue;
            };
            let placed = match root {
                Root::Group(id) => groups.iter().find(|group| group.id == id).cloned(),
                Root::Chunk(_) => None,
            };
            let direct = placed.as_ref().and_then(|_| Self::direct(&chunks, &groups));
            let Some(placed) = placed.filter(|group| {
                group.backdrop_blur.is_none()
                    && (group.transform != Affine::IDENTITY || direct.is_some())
            }) else {
                plane.0.extend(chunks);
                plane.1.extend(groups);
                continue;
            };
            steps.push(Step::Plane(scene_of(std::mem::take(&mut plane))));
            if let Some(root) = groups.iter_mut().find(|group| group.id == placed.id) {
                root.transform = Affine::IDENTITY;
                root.opacity = 1.;
            }
            steps.push(Step::Group(placed, scene_of((chunks, groups)), direct));
        }
        if steps.is_empty() {
            return None;
        }
        steps.push(Step::Plane(scene_of(plane)));
        Some(steps)
    }

    /// Binds `texture` for the composite.
    pub(crate) fn bind(&self, device: &wgpu::Device, texture: &wgpu::Texture) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("polymer layer"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(
                    &texture.create_view(&Default::default()),
                ),
            }],
        })
    }

    /// A target of `size` vello can render into and the composite can draw.
    pub(crate) fn target(&self, device: &wgpu::Device, (width, height): (u32, u32)) -> Target {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("polymer layer"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("polymer layer"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        Target {
            texture,
            view,
            bind,
        }
    }

    /// The target `group` is rasterized into and the part of its space it covers, when
    /// `scene`, its content, differs from what it was last rasterized from or `animates`.
    pub(crate) fn stale(
        &mut self,
        device: &wgpu::Device,
        group: &ShellCompositionGroup,
        scene: &CompositionScene,
        animates: bool,
    ) -> Option<(&wgpu::TextureView, Rect)> {
        let region = group.bounds.expand();
        let content = Content {
            chunks: scene
                .raster_chunks
                .iter()
                .map(|chunk| {
                    let ShellRasterChunk {
                        id,
                        scene,
                        bounds,
                        z_order,
                        group,
                    } = chunk.clone();
                    (id, bounds, z_order, group, scene)
                })
                .collect(),
            groups: scene.composition_groups.clone(),
        };
        let current = self
            .groups
            .get(&group.id)
            .is_some_and(|rasterized| rasterized.region == region && rasterized.content == content);
        if current && !animates {
            return None;
        }
        if !current {
            let size = (region.width() as u32, region.height() as u32);
            let target = match self.groups.remove(&group.id) {
                Some(rasterized) if rasterized.region.size() == region.size() => rasterized.target,
                _ => self.target(device, size),
            };
            self.groups.insert(
                group.id,
                Rasterized {
                    target,
                    region,
                    content,
                },
            );
        }
        let rasterized = self.groups.get(&group.id)?;
        Some((&rasterized.target.view, region))
    }

    /// Forgets the groups no longer drawn on their own, and the planes past `planes`.
    pub(crate) fn retain(&mut self, groups: &[u64], planes: usize) {
        self.groups.retain(|group, _| groups.contains(group));
        self.planes.truncate(planes);
        self.planes.resize_with(planes, Plane::default);
    }

    /// The mapping from `region` to normalized coordinates within it.
    fn unit(region: Rect) -> Affine {
        Affine::scale_non_uniform(1. / region.width().max(1.), 1. / region.height().max(1.))
            * Affine::translate(-region.origin().to_vec2())
    }

    /// Draws each of `quads`, a source, the transform from its space to the frame's and its
    /// opacity, over a clear `view` of `size`, in order.
    pub(crate) fn composite(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        (width, height): (u32, u32),
        quads: &[(Source, Affine, f32)],
    ) {
        let drawn = quads
            .iter()
            .filter_map(|(source, transform, opacity)| {
                let (bind, region, uv, straight) = match source {
                    Source::Plane(plane) => {
                        let target = self.planes.get(*plane)?.target.as_ref()?;
                        let size = target.texture.size();
                        let region = Rect::new(0., 0., f64::from(size.width), f64::from(size.height));
                        (&target.bind, region, Self::unit(region), 1.)
                    }
                    Source::Group(group) => {
                        let rasterized = self.groups.get(group)?;
                        let region = rasterized.region;
                        (&rasterized.target.bind, region, Self::unit(region), 1.)
                    }
                    Source::Banner(bind, shape, uv) => (bind, *shape, *uv, 0.),
                };
                Some((bind, *transform, region, uv, *opacity, straight))
            })
            .collect::<Vec<_>>();
        let vertices = drawn
            .iter()
            .flat_map(|(_, transform, region, uv, opacity, straight)| {
                let corners = [
                    Point::new(region.x0, region.y0),
                    Point::new(region.x1, region.y0),
                    Point::new(region.x1, region.y1),
                    Point::new(region.x0, region.y1),
                ]
                .map(|corner| {
                    let at = *transform * corner;
                    let mapped = *uv * corner;
                    Vertex {
                        position: [
                            (at.x / f64::from(width) * 2. - 1.) as f32,
                            (1. - at.y / f64::from(height) * 2.) as f32,
                        ],
                        uv: [mapped.x as f32, mapped.y as f32],
                        opacity: *opacity,
                        straight: *straight,
                    }
                });
                [0, 1, 2, 0, 2, 3].map(|corner| corners[corner])
            })
            .collect::<Vec<_>>();
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("polymer layer"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("polymer layer"),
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
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, buffer.slice(..));
        for (quad, (bind, ..)) in drawn.iter().enumerate() {
            pass.set_bind_group(0, *bind, &[]);
            let first = quad as u32 * 6;
            pass.draw(first..first + 6, 0..1);
        }
    }
}
