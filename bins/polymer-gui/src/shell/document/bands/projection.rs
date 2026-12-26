use super::{BandFragment, BandedScene, CompositingGroup, OpenLayer, compositing::FragmentBuilder};
use crate::shell::document::MAX_RASTER_EXTENT;
use anyrender::{Paint, recording::RenderCommand};
use blitz_paint::ProjectedLayer;
use kurbo::{Rect, Shape};

const PROJECTED_GROUP: u64 = super::ISOLATED_GROUP | super::DYNAMIC_GROUP;

impl OpenLayer {
    fn projected_clip(&self, clip: Rect) -> Option<Rect> {
        let [_, b, c, ..] = self.transform.as_coeffs();
        let rect = self.clip.bounding_box();
        if self.masked
            || self.blend.is_some_and(|blend| blend != Default::default())
            || self.filter.is_some()
            || self.backdrop_filter.is_some()
            || b != 0.0
            || c != 0.0
            || (self.clip.area().abs() - rect.area()).abs() > 1e-3
        {
            return None;
        }
        Some(clip.intersect(self.transform.transform_rect_bbox(rect)))
    }
}

impl BandedScene<'_, anyrender::Scene> {
    fn projected_bounds(&self, layer: &ProjectedLayer) -> Option<Rect> {
        let mut bounds = layer.bounds;
        let mut clips = Vec::<Rect>::new();
        for command in &layer.scene.commands {
            let clip = match command {
                RenderCommand::PushLayer(push)
                    if push.filter.is_none() && push.backdrop_filter.is_none() =>
                {
                    push.transform.transform_rect_bbox(push.clip.bounding_box())
                }
                RenderCommand::PushClipLayer(push) => {
                    push.transform.transform_rect_bbox(push.clip.bounding_box())
                }
                RenderCommand::PushMaskLayer(push) => {
                    push.transform.transform_rect_bbox(push.clip.bounding_box())
                }
                RenderCommand::PopLayer => {
                    clips.pop();
                    continue;
                }
                RenderCommand::Fill(fill) if matches!(fill.brush, Paint::Resource(_)) => {
                    return None;
                }
                _ => {
                    let draw = FragmentBuilder::draw_bounds(command)?;
                    let draw = clips.last().map_or(draw, |clip| draw.intersect(*clip));
                    if !draw.is_zero_area() {
                        bounds = bounds.union(draw);
                    }
                    continue;
                }
            };
            clips.push(clips.last().map_or(clip, |parent| clip.intersect(*parent)));
        }
        let extent = bounds.width().max(bounds.height()) * self.scale;
        (bounds.is_finite() && extent + 4.0 <= MAX_RASTER_EXTENT).then_some(bounds)
    }

    pub fn project(&mut self, layer: ProjectedLayer) {
        if layer.scene.commands.is_empty() {
            return;
        }
        let clip = self.stack.iter().try_fold(layer.viewport, |clip, open| {
            if self.promoted_layers.contains_key(&open.id) {
                return None;
            }
            open.projected_clip(clip)
        });
        let id = PROJECTED_GROUP
            | (layer.node_id.as_u64() & ((1 << polymer_composition::WINDOW_SHIFT) - 1));
        let Some((clip, bounds)) = clip.zip(self.projected_bounds(&layer)) else {
            return ProjectedLayer::paint(self, layer);
        };
        if clip.is_zero_area() {
            return;
        }
        let group = CompositingGroup {
            id,
            parent: None,
            transform: kurbo::Affine::IDENTITY,
            projection: None,
            blend: peniko::Mix::Normal,
            hinted: false,
            bounds: clip,
            opacity: self.stack.iter().map(|open| open.alpha).product(),
            shadow: None,
            backdrop_blur: None,
            filter: None,
        };
        let fragment = BandFragment {
            band: self.current,
            group: Some(id),
            bounds: Some(bounds),
            scene: layer.scene,
            projection: Some(layer.projection),
        };
        self.projected.insert(self.current, (fragment, group));
        self.advance_band();
    }
}
