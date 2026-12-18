use crate::{
    gpu::{Batch, Vertex},
    raster::RasterLayer,
};
use kurbo::Rect;
use polymer_composition::{
    CompositionScene, RasterChunkId, ShellCompositionGroup, ShellRasterChunk, window_of,
};
use std::collections::HashMap;
use winit::dpi::PhysicalSize;

enum Node<'a> {
    Group(&'a ShellCompositionGroup),
    Chunk(&'a ShellRasterChunk),
}

/// One window's part of a published scene, as draw batches in paint order.
/// Each group clips its descendants to its bounds and scales their opacity.
pub(crate) struct SceneBatches<'a> {
    children: HashMap<Option<u64>, Vec<(i32, Node<'a>)>>,
    rasters: &'a HashMap<RasterChunkId, RasterLayer>,
    batches: Vec<Batch<'a>>,
}

impl<'a> SceneBatches<'a> {
    pub fn collect(
        scene: Option<&'a CompositionScene>,
        rasters: &'a HashMap<RasterChunkId, RasterLayer>,
        size: PhysicalSize<u32>,
        window: u8,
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
        for nodes in children.values_mut() {
            nodes.sort_by_key(|(z_order, _)| *z_order);
        }
        let mut batches = Self {
            children,
            rasters,
            batches: Vec::new(),
        };
        let window = Rect::new(0., 0., f64::from(size.width), f64::from(size.height));
        batches.walk(None, window, 1.);
        batches.batches
    }

    fn walk(&mut self, parent: Option<u64>, clip: Rect, opacity: f32) {
        let Some(nodes) = self.children.remove(&parent) else {
            return;
        };
        for (_, node) in nodes {
            match node {
                Node::Group(group) => {
                    let clip = clip.intersect(group.bounds);
                    let opacity = opacity * group.opacity.clamp(0., 1.);
                    if clip.area() > 0. && opacity > 0. {
                        self.walk(Some(group.id), clip, opacity);
                    }
                }
                Node::Chunk(chunk) => self.push_chunk(chunk, clip, opacity),
            }
        }
    }

    fn push_chunk(&mut self, chunk: &ShellRasterChunk, clip: Rect, opacity: f32) {
        let Some(raster) = self.rasters.get(&chunk.id) else {
            return;
        };
        let clip = clip.intersect(chunk.bounds);
        if clip.area() <= 0. || opacity <= 0. {
            return;
        }
        let [x0, y0] = [chunk.bounds.x0 as f32, chunk.bounds.y0 as f32];
        let [x1, y1] = [
            x0 + raster.extent.width as f32,
            y0 + raster.extent.height as f32,
        ];
        let corner = |position: [f32; 2], uv: [f32; 2]| Vertex {
            position,
            uv,
            color: [opacity; 4],
            premultiply: 1.,
        };
        let x = clip.x0.floor().max(0.);
        let y = clip.y0.floor().max(0.);
        self.batches.push(Batch {
            bind: &raster.bind,
            vertices: vec![
                corner([x0, y0], [0., 0.]),
                corner([x1, y0], [1., 0.]),
                corner([x1, y1], [1., 1.]),
                corner([x0, y1], [0., 1.]),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            scissor: [
                x as u32,
                y as u32,
                (clip.x1.ceil() - x).max(0.) as u32,
                (clip.y1.ceil() - y).max(0.) as u32,
            ],
        });
    }
}
