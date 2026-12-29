//! Groups that move on their own, at any depth, each rasterized into textures of their
//! own and composited moved, over planes holding the root content between them that are
//! redrawn only where they change.
use crate::damage::Damage;
use anyrender::{Paint, recording::RenderCommand};
use bytemuck::{Pod, Zeroable};
use kurbo::{Affine, Point, Rect, Shape};
use peniko::{ImageData, Mix};
use polymer_banner::BannerImages;
use polymer_composition::{
    CompositionProjection, CompositionScene, RasterChunkId, ShellCompositionGroup,
    ShellRasterChunk, VideoImages, window_of,
};
use std::collections::HashMap;
use vello::wgpu;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 3],
    uv: [f32; 2],
    opacity: f32,
    sampling: f32,
}

/// An item of a group's paint order, or the root's.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Root {
    Chunk(RasterChunkId),
    Group(u64),
}

/// One step of the root's paint order: the root content between two groups drawn on their
/// own, or a run of such a group's content between the groups inside it drawn on their own,
/// painted in the group's space, moved to the origin unless it is a banner. A run's group has
/// the run's bounds and the transform and opacity it is composited with, and its key is the
/// group's id and the run's first item.
pub(crate) enum Step {
    Plane(CompositionScene),
    Group(Key, ShellCompositionGroup, CompositionScene, Option<Direct>),
}

/// The grid a run's bounds snap out to, so content moving within it keeps its plane.
const RUN_GRID: f64 = 128.;

/// Chunks and groups of a scene.
type Content<'a> = (Vec<&'a ShellRasterChunk>, Vec<&'a ShellCompositionGroup>);

/// What a run of a group's content is known by: the group's id and the run's first item.
pub(crate) type Key = (u64, Root);

/// The paint order of each group of a scene, and of its root.
struct Tree<'a> {
    scene: &'a CompositionScene,
    chunks: HashMap<RasterChunkId, &'a ShellRasterChunk>,
    groups: HashMap<u64, &'a ShellCompositionGroup>,
    children: HashMap<Option<u64>, Vec<Root>>,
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
#[derive(PartialEq)]
pub(crate) enum Source {
    Plane(usize),
    Group(Key),
    Banner(wgpu::BindGroup, Rect, Affine),
}

#[derive(PartialEq)]
pub(crate) struct Quad {
    pub(crate) source: Source,
    pub(crate) transform: Affine,
    pub(crate) projection: Option<CompositionProjection>,
    pub(crate) opacity: f32,
    pub(crate) blend: Mix,
}

impl Direct {
    pub(crate) fn bounds(&self, space: Affine) -> Rect {
        (space * self.transform).transform_rect_bbox(self.shape)
    }

    /// The source composited for this banner bound as `bind`, and the transform from its
    /// space to the group's.
    pub(crate) fn source(&self, bind: wgpu::BindGroup) -> (Source, Affine) {
        (Source::Banner(bind, self.shape, self.uv), self.transform)
    }
}

/// A texture vello renders or copies into, and its binding for the composite.
pub(crate) struct Target {
    pub(crate) texture: wgpu::Texture,
    bind: wgpu::BindGroup,
}

/// The content between groups drawn on their own, at the root or in a group, as last drawn.
#[derive(Default)]
pub(crate) struct Plane {
    pub(crate) damage: Damage,
    pub(crate) target: Option<Target>,
    pub(crate) filled: Rect,
}

impl Plane {
    pub(crate) fn regions(&mut self, changed: Vec<Rect>, visible: Rect) -> Vec<Rect> {
        if self.filled.area() <= 0. {
            self.filled = visible;
            return vec![visible];
        }
        let old = self.filled;
        let next = old.union(visible);
        let mut regions = changed
            .into_iter()
            .map(|area| area.intersect(old))
            .collect::<Vec<_>>();
        regions.extend([
            Rect::new(next.x0, next.y0, next.x1, old.y0),
            Rect::new(next.x0, old.y1, next.x1, next.y1),
            Rect::new(next.x0, old.y0, old.x0, old.y1),
            Rect::new(old.x1, old.y0, next.x1, old.y1),
        ]);
        self.filled = next;
        regions.retain(|area| area.area() > 0.);
        regions
    }
}

/// Where a plane is drawn: the root's by its index, or a group's by its key.
#[derive(Clone, Copy)]
pub(crate) enum Slot {
    Root(usize),
    Group(Key),
}

pub(crate) struct Layers {
    vertices: Option<wgpu::Buffer>,
    pipeline: wgpu::RenderPipeline,
    screen: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    pub(crate) planes: Vec<Plane>,
    groups: HashMap<Key, Plane>,
}

const SHADER: &str = r#"
struct Vertex { @location(0) position: vec3f, @location(1) uv: vec2f, @location(2) opacity: f32, @location(3) sampling: f32 }
struct Varying { @builtin(position) position: vec4f, @location(0) uv: vec2f, @location(1) @interpolate(flat) opacity: f32, @location(2) @interpolate(flat) sampling: f32 }
@group(0) @binding(0) var image: texture_2d<f32>;

@vertex fn vertex(vertex: Vertex) -> Varying {
    return Varying(vec4f(vertex.position.xy, vertex.position.z - 0.02, vertex.position.z), vertex.uv, vertex.opacity, vertex.sampling);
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
    if shaded.sampling == 2. {
        let color = textureLoad(image, vec2i(shaded.position.xy), 0);
        return vec4f(color.rgb * color.a, color.a) * shaded.opacity;
    }
    let pixel = shaded.uv * vec2f(textureDimensions(image));
    if shaded.sampling == 3. {
        let color = textureLoad(image, vec2i(pixel), 0);
        return vec4f(color.rgb * color.a, color.a) * shaded.opacity;
    }
    let at = pixel - 0.5;
    let base = vec2i(floor(at));
    let weight = fract(at);
    if shaded.sampling == 4. {
        let start = vec2i(i32(pixel.x), base.y);
        return mix(texel(start, 1.), texel(start + vec2i(0, 1), 1.), weight.y) * shaded.opacity;
    }
    if shaded.sampling == 5. {
        let start = vec2i(base.x, i32(pixel.y));
        return mix(texel(start, 1.), texel(start + vec2i(1, 0), 1.), weight.x) * shaded.opacity;
    }
    let straight = shaded.sampling;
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
        let pipeline = |blend: wgpu::BlendComponent| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("polymer layer"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32, 3 => Float32],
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
                        color: blend,
                        alpha: blend,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
        };
        let screen = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::OneMinusDst,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        Self {
            vertices: None,
            pipeline: pipeline(over),
            screen: pipeline(screen),
            layout,
            planes: Vec::new(),
            groups: HashMap::new(),
        }
    }

    /// The banner `chunks` and `groups`, a root group's content, consist of, drawn
    /// unclipped and unmoved within the group.
    fn direct(chunks: &[&ShellRasterChunk], groups: &[&ShellCompositionGroup]) -> Option<Direct> {
        let [chunk] = chunks else {
            return None;
        };
        if groups
            .iter()
            .any(|group| group.transform != Affine::IDENTITY)
        {
            return None;
        }
        let mut fills = chunk
            .scene
            .commands
            .iter()
            .filter_map(|command| match command {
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
        if !BannerImages::is_placeholder(&brush.image) && VideoImages::video(&brush.image).is_none()
        {
            return None;
        }
        let mut shape = fill.shape.bounding_box();
        if (fill.shape.area().abs() - shape.area()).abs() >= 1e-3
            || fill.transform.determinant() == 0.
        {
            return None;
        }
        let inverse = fill.transform.inverse();
        for command in &chunk.scene.commands {
            let clip = match command {
                RenderCommand::Fill(_) => break,
                RenderCommand::PushClipLayer(clip) => clip,
                _ => return None,
            };
            let bounds = clip.clip.bounding_box();
            let relative = inverse * clip.transform;
            let [_, b, c, ..] = relative.as_coeffs();
            if b != 0. || c != 0. || (clip.clip.area().abs() - bounds.area()).abs() >= 1e-3 {
                return None;
            }
            shape = shape.intersect(relative.transform_rect_bbox(bounds));
        }
        if shape.is_zero_area() {
            return None;
        }
        let image = brush.image.clone();
        let size =
            Affine::scale_non_uniform(1. / f64::from(image.width), 1. / f64::from(image.height));
        Some(Direct {
            uv: size * fill.brush_transform.unwrap_or_default().inverse(),
            transform: Affine::translate(chunk.bounds.origin().to_vec2()) * fill.transform,
            shape,
            image,
        })
    }

    /// Splits `scene` at the groups drawn on their own, or gives `None` when it has none.
    pub(crate) fn steps(scene: &CompositionScene) -> Option<Vec<Step>> {
        let tree = Tree::new(scene);
        let mut steps = Vec::new();
        let mut plane = (Vec::new(), Vec::new());
        for &item in tree.children(None) {
            match item {
                Root::Group(id) if tree.layered(id) => {
                    steps.push(Step::Plane(tree.scene(None, std::mem::take(&mut plane))));
                    tree.split(id, (Affine::IDENTITY, 1., Mix::Normal), &mut steps);
                }
                item => tree.collect(item, &mut plane),
            }
        }
        if steps.is_empty() {
            return None;
        }
        steps.push(Step::Plane(tree.scene(None, plane)));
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
        Target { texture, bind }
    }

    /// The plane drawing `slot`.
    pub(crate) fn plane(&mut self, slot: Slot) -> &mut Plane {
        match slot {
            Slot::Root(index) => &mut self.planes[index],
            Slot::Group(key) => self.groups.entry(key).or_default(),
        }
    }

    /// Forgets the groups no longer drawn on their own, and the planes past `planes`.
    pub(crate) fn retain(&mut self, groups: &[Key], planes: usize) {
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
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        (width, height): (u32, u32),
        quads: &[Quad],
    ) {
        let viewport = Rect::new(0., 0., f64::from(width), f64::from(height));
        let drawn = quads
            .iter()
            .filter_map(|quad| {
                let clip = quad
                    .projection
                    .map_or(viewport, |projection| projection.clip.intersect(viewport));
                let clip = Rect::new(
                    (clip.x0 - 0.5).ceil().max(0.),
                    (clip.y0 - 0.5).ceil().max(0.),
                    (clip.x1 - 0.5).ceil(),
                    (clip.y1 - 0.5).ceil(),
                );
                if clip.is_zero_area() || quad.opacity <= 0. {
                    return None;
                }
                let (bind, region, uv, sampling) = match &quad.source {
                    Source::Plane(plane) => {
                        let target = self.planes.get(*plane)?.target.as_ref()?;
                        let size = target.texture.size();
                        let region =
                            Rect::new(0., 0., f64::from(size.width), f64::from(size.height));
                        (&target.bind, region, Self::unit(region), 2.)
                    }
                    Source::Group(group) => {
                        let target = self.groups.get(group)?.target.as_ref()?;
                        let size = target.texture.size();
                        let region =
                            Rect::new(0., 0., f64::from(size.width), f64::from(size.height));
                        let sampling = match (quad.projection, quad.transform.as_coeffs()) {
                            (None, [1., 0., 0., 1., x, y]) => {
                                match (x.fract() == 0., y.fract() == 0.) {
                                    (true, true) => 3.,
                                    (true, false) => 4.,
                                    (false, true) => 5.,
                                    _ => 1.,
                                }
                            }
                            _ => 1.,
                        };
                        (&target.bind, region, Self::unit(region), sampling)
                    }
                    Source::Banner(bind, shape, uv) => (bind, *shape, *uv, 0.),
                };
                Some((bind, quad, region, uv, sampling, clip))
            })
            .collect::<Vec<_>>();
        static FIRST_PROJECTION: std::sync::Once = std::sync::Once::new();
        if drawn.iter().any(|(_, quad, ..)| quad.projection.is_some()) {
            FIRST_PROJECTION
                .call_once(|| tracing::info!("compositing shell perspective on the GPU"));
        }
        let vertices = drawn
            .iter()
            .flat_map(|(_, quad, region, uv, sampling, _)| {
                let corners = [
                    Point::new(region.x0, region.y0),
                    Point::new(region.x1, region.y0),
                    Point::new(region.x1, region.y1),
                    Point::new(region.x0, region.y1),
                ]
                .map(|corner| {
                    let [x, y, w] = quad.projection.map_or_else(
                        || {
                            let at = quad.transform * corner;
                            [at.x, at.y, 1.]
                        },
                        |projection| {
                            projection
                                .rows
                                .map(|[a, b, c]| a * corner.x + b * corner.y + c)
                        },
                    );
                    let mapped = *uv * corner;
                    Vertex {
                        position: [
                            (x / f64::from(width) * 2. - w) as f32,
                            (w - y / f64::from(height) * 2.) as f32,
                            w as f32,
                        ],
                        uv: [mapped.x as f32, mapped.y as f32],
                        opacity: quad.opacity,
                        sampling: *sampling,
                    }
                });
                [0, 1, 2, 0, 2, 3].map(|corner| corners[corner])
            })
            .collect::<Vec<_>>();
        let bytes = bytemuck::cast_slice(&vertices);
        let size = bytes.len() as u64;
        if size > 0
            && self
                .vertices
                .as_ref()
                .is_none_or(|buffer| buffer.size() < size)
        {
            self.vertices = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("polymer layer"),
                size: size.next_power_of_two(),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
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
        if drawn.is_empty() {
            return;
        }
        let Some(buffer) = &self.vertices else { return };
        queue.write_buffer(buffer, 0, bytes);
        pass.set_vertex_buffer(0, buffer.slice(..size));
        for (index, (bind, quad, .., clip)) in drawn.iter().enumerate() {
            pass.set_scissor_rect(
                clip.x0 as u32,
                clip.y0 as u32,
                clip.width() as u32,
                clip.height() as u32,
            );
            pass.set_pipeline(match quad.blend {
                Mix::Screen => &self.screen,
                _ => &self.pipeline,
            });
            pass.set_bind_group(0, *bind, &[]);
            let first = index as u32 * 6;
            pass.draw(first..first + 6, 0..1);
        }
    }
}

impl<'a> Tree<'a> {
    fn new(scene: &'a CompositionScene) -> Self {
        let chunks = scene
            .raster_chunks
            .iter()
            .filter(|chunk| chunk.id.window() == 0)
            .map(|chunk| (chunk.id, chunk))
            .collect::<HashMap<_, _>>();
        let groups = scene
            .composition_groups
            .iter()
            .filter(|group| window_of(group.id) == 0)
            .map(|group| (group.id, group))
            .collect::<HashMap<_, _>>();
        let mut ordered = HashMap::<Option<u64>, Vec<(i32, Root)>>::new();
        for chunk in chunks.values() {
            ordered
                .entry(chunk.group)
                .or_default()
                .push((chunk.z_order, Root::Chunk(chunk.id)));
        }
        for group in groups.values() {
            ordered
                .entry(group.parent)
                .or_default()
                .push((group.z_order, Root::Group(group.id)));
        }
        let children = ordered
            .into_iter()
            .map(|(parent, mut items)| {
                items.sort_by_key(|(z_order, _)| *z_order);
                (parent, items.into_iter().map(|(_, item)| item).collect())
            })
            .collect();
        Self {
            scene,
            chunks,
            groups,
            children,
        }
    }

    fn children(&self, parent: Option<u64>) -> &[Root] {
        self.children.get(&parent).map_or(&[], Vec::as_slice)
    }

    /// Adds `item` and all it holds to `into`.
    fn collect(&self, item: Root, into: &mut Content<'a>) {
        match item {
            Root::Chunk(id) => into.0.extend(self.chunks.get(&id).copied()),
            Root::Group(id) => {
                into.1.extend(self.groups.get(&id).copied());
                for &child in self.children(Some(id)) {
                    self.collect(child, into);
                }
            }
        }
    }

    /// A scene of `root`, if any, and `content`, its paint order counted from its first
    /// chunk so that content painted before it does not reorder it.
    fn scene(
        &self,
        root: Option<ShellCompositionGroup>,
        (chunks, groups): Content<'a>,
    ) -> CompositionScene {
        let first = chunks
            .iter()
            .map(|chunk| chunk.z_order)
            .min()
            .unwrap_or_default();
        CompositionScene {
            revision: self.scene.revision,
            raster_chunks: chunks
                .into_iter()
                .map(|chunk| ShellRasterChunk {
                    z_order: chunk.z_order - first,
                    ..chunk.clone()
                })
                .collect(),
            composition_groups: root
                .into_iter()
                .chain(groups.into_iter().cloned())
                .map(|group| ShellCompositionGroup {
                    z_order: group.z_order.saturating_sub(first),
                    ..group
                })
                .collect(),
            width: self.scene.width,
            height: self.scene.height,
            mip_generation: self.scene.mip_generation,
            captures: Vec::new(),
        }
    }

    /// What `items` hold.
    fn content(&self, items: &[Root]) -> Content<'a> {
        let mut content = (Vec::new(), Vec::new());
        for &item in items {
            self.collect(item, &mut content);
        }
        content
    }

    fn direct(&self, id: u64) -> Option<Direct> {
        let (chunks, groups) = self.content(self.children(Some(id)));
        Layers::direct(&chunks, &groups)
    }

    /// Whether group `id` is drawn on its own: it moves, mixes, is a banner or holds a group drawn
    /// on its own, and samples nothing beneath it.
    fn layered(&self, id: u64) -> bool {
        self.groups.get(&id).is_some_and(|group| {
            group.backdrop_blur.is_none()
                && (group.hinted
                    || group.transform != Affine::IDENTITY
                    || group.blend != Mix::Normal
                    || self.direct(id).is_some()
                    || self
                        .children(Some(id))
                        .iter()
                        .any(|item| matches!(item, Root::Group(child) if self.layered(*child))))
        })
    }

    /// Adds the steps that draw group `id`, composited through `space`, with `opacity` and
    /// mixed by `blend` unless it mixes on its own, its content cut at the groups inside it
    /// drawn on their own.
    fn split(&self, id: u64, (space, opacity, blend): (Affine, f32, Mix), steps: &mut Vec<Step>) {
        let Some(group) = self.groups.get(&id) else {
            return;
        };
        let blend = if group.blend == Mix::Normal {
            blend
        } else {
            group.blend
        };
        let placed = (
            space * group.transform,
            opacity * group.opacity.clamp(0., 1.),
            blend,
        );
        let mut run = Vec::new();
        for &item in self.children(Some(id)) {
            match item {
                Root::Group(child) if self.layered(child) => {
                    self.run(id, &mut run, placed, steps);
                    self.split(child, placed, steps);
                }
                item => run.push(item),
            }
        }
        self.run(id, &mut run, placed, steps);
    }

    /// Adds the step drawing `run`, a run of group `id`'s content, and takes it.
    fn run(
        &self,
        id: u64,
        run: &mut Vec<Root>,
        (transform, opacity, blend): (Affine, f32, Mix),
        steps: &mut Vec<Step>,
    ) {
        let (Some(group), Some(&first)) = (self.groups.get(&id), run.first()) else {
            return;
        };
        let items = std::mem::take(run);
        let bounds = items
            .iter()
            .filter_map(|item| match item {
                Root::Chunk(chunk) => self
                    .chunks
                    .get(chunk)
                    .and_then(|chunk| Damage::drawn(chunk)),
                Root::Group(child) => self
                    .groups
                    .get(child)
                    .map(|child| child.transform.transform_rect_bbox(child.bounds)),
            })
            .reduce(|bounds, other| bounds.union(other))
            .unwrap_or(group.bounds);
        let screen = Rect::new(
            0.,
            0.,
            f64::from(self.scene.width),
            f64::from(self.scene.height),
        );
        let bounds =
            match group.projection.is_none() && transform.determinant().abs() > f64::EPSILON {
                true => {
                    let seen = transform.inverse().transform_rect_bbox(screen);
                    let (width, height) = (screen.width().max(1.), screen.height().max(1.));
                    bounds.intersect(Rect::new(
                        (seen.x0 / width).floor() * width - width,
                        (seen.y0 / height).floor() * height - height,
                        (seen.x1 / width).ceil() * width + width,
                        (seen.y1 / height).ceil() * height + height,
                    ))
                }
                false => bounds,
            };
        let bounds = Rect::new(
            (bounds.x0 / RUN_GRID).floor() * RUN_GRID,
            (bounds.y0 / RUN_GRID).floor() * RUN_GRID,
            (bounds.x1 / RUN_GRID).ceil() * RUN_GRID,
            (bounds.y1 / RUN_GRID).ceil() * RUN_GRID,
        );
        let content = self.content(&items);
        let direct = group
            .projection
            .is_none()
            .then(|| Layers::direct(&content.0, &content.1))
            .flatten();
        let mut placed = ShellCompositionGroup {
            bounds,
            transform,
            opacity,
            blend,
            ..(*group).clone()
        };
        let mut root = ShellCompositionGroup {
            parent: None,
            transform: Affine::IDENTITY,
            projection: None,
            opacity: 1.,
            blend: Mix::Normal,
            bounds,
            ..(*group).clone()
        };
        let mut size = (self.scene.width, self.scene.height);
        if direct.is_none() {
            let origin = bounds.origin().to_vec2();
            root.transform = Affine::translate(-origin);
            placed.transform = transform * Affine::translate(origin);
            if let Some(projection) = &mut placed.projection {
                for [a, b, c] in &mut projection.rows {
                    *c += *a * origin.x + *b * origin.y;
                }
            }
            size = (bounds.width().ceil() as u32, bounds.height().ceil() as u32);
        }
        let scene = CompositionScene {
            width: size.0,
            height: size.1,
            ..self.scene(Some(root), content)
        };
        steps.push(Step::Group((id, first), placed, scene, direct));
    }
}
