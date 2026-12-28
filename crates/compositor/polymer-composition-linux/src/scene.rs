use crate::{
    gpu::{Batch, Vertex},
    raster::RasterLayer,
    surfaces::Surfaces,
};
use kurbo::{Affine, Rect};
use polymer_composition::{
    CompositionProperty, CompositionScene, RasterChunkId, ShellCompositionGroup, ShellRasterChunk,
    SurfaceLayer, window_of,
};
use std::{collections::HashMap, time::Instant};
use vello::wgpu;
use winit::dpi::PhysicalSize;

enum Node<'a> {
    Group(&'a ShellCompositionGroup),
    Chunk(&'a ShellRasterChunk),
    Surface(&'a SurfaceLayer),
}

/// One window's part of a published scene, as draw batches in paint order.
/// Each group clips its descendants to its bounds and scales their opacity.
pub(crate) struct SceneBatches<'a> {
    children: HashMap<Option<u64>, Vec<(i32, Node<'a>)>>,
    rasters: &'a HashMap<RasterChunkId, RasterLayer>,
    surfaces: &'a Surfaces,
    batches: Vec<Batch<'a>>,
    now: Instant,
}

impl<'a> SceneBatches<'a> {
    pub fn collect(
        scene: Option<&'a CompositionScene>,
        rasters: &'a HashMap<RasterChunkId, RasterLayer>,
        surfaces: &'a Surfaces,
        size: PhysicalSize<u32>,
        window: u8,
        now: Instant,
    ) -> Vec<Batch<'a>> {
        let Some(scene) = scene else {
            return Vec::new();
        };
        let mut children: HashMap<Option<u64>, Vec<(i32, Node<'a>)>> = HashMap::new();
        for group in scene
            .composition_groups
            .iter()
            .filter(|group| window_of(group.id) == window)
        {
            children
                .entry(group.parent)
                .or_default()
                .push((group.z_order, Node::Group(group)));
        }
        for chunk in scene
            .raster_chunks
            .iter()
            .filter(|chunk| chunk.id.window() == window)
        {
            children
                .entry(chunk.group)
                .or_default()
                .push((chunk.z_order, Node::Chunk(chunk)));
        }
        for layer in surfaces
            .layers()
            .iter()
            .filter(|layer| layer.parent.map_or(0, window_of) == window)
        {
            children
                .entry(layer.parent)
                .or_default()
                .push((layer.z_order, Node::Surface(layer)));
        }
        for nodes in children.values_mut() {
            nodes.sort_by_key(|(z_order, _)| *z_order);
        }
        let mut batches = Self {
            children,
            rasters,
            surfaces,
            batches: Vec::new(),
            now,
        };
        let window = Rect::new(0., 0., f64::from(size.width), f64::from(size.height));
        batches.walk(None, window, 1., Affine::IDENTITY);
        batches.batches
    }

    /// Batches what `parent` holds, clipped to `clip` in the window's space, which `space`
    /// maps `parent`'s space to.
    fn walk(&mut self, parent: Option<u64>, clip: Rect, opacity: f32, space: Affine) {
        let Some(nodes) = self.children.remove(&parent) else {
            return;
        };
        for (_, node) in nodes {
            match node {
                Node::Group(group) => {
                    let mut space = space * group.transform;
                    let mut opacity = opacity * group.opacity.clamp(0., 1.);
                    for track in &group.animations {
                        let t = track.sample_at(self.now);
                        if let CompositionProperty::Opacity([a, b]) = track.property {
                            opacity *= (a + (b - a) * t).clamp(0., 1.) as f32;
                        } else if let Some(transform) = track.property.transform(t) {
                            space *= transform;
                        }
                    }
                    let clip = clip.intersect(space.transform_rect_bbox(group.bounds));
                    if clip.area() > 0. && opacity > 0. {
                        let start = self.batches.len();
                        self.walk(Some(group.id), clip, opacity, space);
                        if group.blend == vello::peniko::Mix::Screen {
                            self.batches[start..]
                                .iter_mut()
                                .for_each(|batch| batch.screen = true);
                        }
                    }
                }
                Node::Chunk(chunk) => self.push_chunk(chunk, clip, opacity, space),
                Node::Surface(layer) => self.push_surface(layer, clip, opacity, space),
            }
        }
    }

    fn push_chunk(&mut self, chunk: &ShellRasterChunk, clip: Rect, opacity: f32, space: Affine) {
        let Some(raster) = self.rasters.get(&chunk.id) else {
            return;
        };
        let clip = if chunk.projection.is_some() {
            clip
        } else {
            clip.intersect(space.transform_rect_bbox(chunk.bounds))
        };
        if clip.area() <= 0. || opacity <= 0. {
            return;
        }
        let [x0, y0] = [chunk.bounds.x0 as f32, chunk.bounds.y0 as f32];
        let [x1, y1] = [
            x0 + raster.extent.width as f32,
            y0 + raster.extent.height as f32,
        ];
        let corners = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|[x, y]| {
            let Some(projection) = chunk.projection else {
                return [x, y, 1.];
            };
            let [u, v, w] = projection
                .0
                .map(|[a, b, c]| (a * f64::from(x - x0) + b * f64::from(y - y0) + c) as f32);
            [u + x0 * w, v + y0 * w, w]
        });
        let uvs = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        self.push(
            &raster.bind,
            corners.into_iter().zip(uvs),
            (clip, space),
            [opacity, 1.],
        );
    }

    /// Draws a captured stream opaque, whatever alpha the guest left in it.
    fn push_surface(&mut self, layer: &SurfaceLayer, clip: Rect, opacity: f32, space: Affine) {
        let [x0, y0, x1, y1] = layer.placement.destination;
        let bounds = Rect::new(f64::from(x0), f64::from(y0), f64::from(x1), f64::from(y1));
        let clip = clip.intersect(space.transform_rect_bbox(bounds));
        let opacity = opacity * layer.placement.opacity.clamp(0., 1.);
        if clip.area() <= 0. || opacity <= 0. {
            return;
        }
        for (bind, corners, uvs) in self.surfaces.quads(layer) {
            let corners = corners.into_iter().map(|[x, y]| [x, y, 1.]);
            self.push(bind, corners.zip(uvs), (clip, space), [opacity, 2.]);
        }
    }

    /// Batches a quad with `corners` in a space `space` maps to the window's, scissored to
    /// `clip` in the window's.
    fn push(
        &mut self,
        bind: &'a wgpu::BindGroup,
        corners: impl Iterator<Item = ([f32; 3], [f32; 2])>,
        (clip, space): (Rect, Affine),
        [opacity, premultiply]: [f32; 2],
    ) {
        let x = clip.x0.floor().max(0.);
        let y = clip.y0.floor().max(0.);
        self.batches.push(Batch {
            bind,
            vertices: corners
                .map(|([x, y, w], uv)| Vertex {
                    position: {
                        let [a, b, c, d, e, f] = space.as_coeffs().map(|value| value as f32);
                        [a * x + c * y + e * w, b * x + d * y + f * w, w]
                    },
                    uv,
                    color: [opacity; 4],
                    premultiply,
                })
                .collect(),
            indices: vec![0, 1, 2, 0, 2, 3],
            scissor: [
                x as u32,
                y as u32,
                (clip.x1.ceil() - x).max(0.) as u32,
                (clip.y1.ceil() - y).max(0.) as u32,
            ],
            screen: false,
        });
    }
}
