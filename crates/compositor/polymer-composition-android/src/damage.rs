//! The part of the shell that changed since it was last drawn, and the culling of the
//! commands that cannot paint inside it.
use anyrender::{Paint, recording::RenderCommand};
use kurbo::{Affine, Rect, Shape, Vec2};
use peniko::ImageData;
use polymer_composition::{
    CompositionScene, RasterChunkId, ShellCompositionGroup, ShellRasterChunk, SurfaceLayer,
    window_of,
};
use std::collections::HashMap;

/// How many commands ahead a command is looked for before it counts as changed.
const LOOKAHEAD: usize = 64;

/// Reaches every pixel, for commands whose effect is not bounded by a shape.
const EVERYWHERE: Rect = Rect::new(-1e9, -1e9, 1e9, 1e9);

/// What was last drawn, to compare the next scene against.
#[derive(Default)]
pub(crate) struct Damage {
    size: (u32, u32),
    mip_generation: u64,
    chunks: HashMap<RasterChunkId, ShellRasterChunk>,
    groups: Vec<ShellCompositionGroup>,
    spaces: HashMap<u64, Affine>,
    surfaces: Vec<SurfaceLayer>,
}

/// A union of areas.
#[derive(Clone, Copy, Default)]
struct Region(Option<Rect>);

/// A layer open while diffing: whether all inside it counts as changed, the area it and the
/// layers around it clip to, whether it is or is inside a mask, the area that mask can
/// change, and the area what it holds covers.
#[derive(Clone, Copy)]
struct Layer {
    changed: bool,
    clip: Rect,
    masked: bool,
    reach: Region,
    drawn: Region,
}

/// The area a recorded command can paint.
trait Bounds {
    fn bounds(&self) -> Option<Rect>;
    /// Whether the command opens a layer the next pop closes.
    fn opens(&self) -> bool;
}

/// Drops the commands that cannot paint inside a region.
pub(crate) trait Cull {
    fn culled(&self, region: Rect) -> Self;
}

impl Damage {
    /// Records `scene` as drawn over everything drawn before, and returns the part of the
    /// scene that must be redrawn: what differs, the areas known `changed`, and fills of
    /// `animated` images.
    pub(crate) fn update(
        &mut self,
        scene: &CompositionScene,
        surfaces: &[SurfaceLayer],
        changed: impl IntoIterator<Item = Rect>,
        animated: impl Fn(&ImageData) -> bool,
    ) -> Option<Rect> {
        let viewport = Rect::new(0., 0., f64::from(scene.width), f64::from(scene.height));
        let mut region = Region::default();
        changed.into_iter().for_each(|area| region.add(area));
        if (self.size, self.mip_generation) != ((scene.width, scene.height), scene.mip_generation) {
            region.add(viewport);
        }
        let groups = scene
            .composition_groups
            .iter()
            .filter(|group| window_of(group.id) == 0)
            .cloned()
            .collect::<Vec<_>>();
        let spaces = Self::spaces(&groups);
        let space = |spaces: &HashMap<u64, Affine>, group: Option<u64>| {
            group.and_then(|group| spaces.get(&group).copied()).unwrap_or_default()
        };
        let mut chunks = HashMap::new();
        for chunk in scene
            .raster_chunks
            .iter()
            .filter(|chunk| chunk.id.window() == 0)
        {
            let mut local = Region::default();
            local.chunk(self.chunks.remove(&chunk.id).as_ref(), chunk, &animated);
            region.include(local, space(&spaces, chunk.group));
            chunks.insert(chunk.id, chunk.clone());
        }
        for stale in self.chunks.values() {
            let mut local = Region::default();
            local.everything(stale);
            region.include(local, space(&self.spaces, stale.group));
        }
        region.changed(
            &self.groups,
            &groups,
            |group| space(&self.spaces, Some(group.id)).transform_rect_bbox(group.bounds),
            |group| space(&spaces, Some(group.id)).transform_rect_bbox(group.bounds),
        );
        let surface_area = |surface: &SurfaceLayer| {
            let [left, top, right, bottom] = surface.placement.destination.map(f64::from);
            Rect::new(left, top, right, bottom)
        };
        region.changed(&self.surfaces, surfaces, surface_area, surface_area);
        *self = Self {
            size: (scene.width, scene.height),
            mip_generation: scene.mip_generation,
            chunks,
            groups,
            spaces,
            surfaces: surfaces.to_vec(),
        };
        region.within(viewport)
    }

    /// The transform from each group's own space to the scene's.
    fn spaces(groups: &[ShellCompositionGroup]) -> HashMap<u64, Affine> {
        let by_id = groups
            .iter()
            .map(|group| (group.id, group))
            .collect::<HashMap<_, _>>();
        groups
            .iter()
            .map(|group| {
                let chain = std::iter::successors(Some(group), |group| {
                    group.parent.and_then(|parent| by_id.get(&parent).copied())
                });
                let space = chain.fold(Affine::IDENTITY, |inner, group| group.transform * inner);
                (group.id, space)
            })
            .collect()
    }

    /// Makes the next update redraw everything.
    pub(crate) fn invalidate(&mut self) {
        self.size = (0, 0);
    }
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            changed: false,
            clip: EVERYWHERE,
            masked: false,
            reach: Region::default(),
            drawn: Region::default(),
        }
    }
}

impl Region {
    fn add(&mut self, rect: Rect) {
        self.0 = Some(self.0.map_or(rect, |region| region.union(rect)));
    }

    /// Adds `local`, an area in a space `space` maps to this region's.
    fn include(&mut self, local: Region, space: Affine) {
        if let Some(area) = local.0 {
            self.add(space.transform_rect_bbox(area));
        }
    }

    /// Adds what `chunk` paints differently from `previous`, the chunk with its id last drawn.
    fn chunk(
        &mut self,
        previous: Option<&ShellRasterChunk>,
        chunk: &ShellRasterChunk,
        animated: &impl Fn(&ImageData) -> bool,
    ) {
        let origin = chunk.bounds.origin().to_vec2();
        match previous {
            Some(previous)
                if (previous.bounds, previous.z_order, previous.group)
                    == (chunk.bounds, chunk.z_order, chunk.group) =>
            {
                self.diff(&previous.scene.commands, &chunk.scene.commands, origin);
            }
            Some(previous) => {
                self.everything(previous);
                self.everything(chunk);
            }
            None => self.everything(chunk),
        }
        let animates = chunk.scene.commands.iter().filter(|command| {
            matches!(command, RenderCommand::Fill(fill)
                if matches!(&fill.brush, Paint::Image(brush) if animated(&brush.image)))
        });
        self.commands(animates, origin);
    }

    /// Adds what `new` paints differently from `old`: the commands either holds that the
    /// other does not hold in the same order, and all inside the layers those open.
    fn diff(&mut self, old: &[RenderCommand], new: &[RenderCommand], origin: Vec2) {
        let (mut kept_old, mut kept_new) = (vec![false; old.len()], vec![false; new.len()]);
        let (mut i, mut j) = (0, 0);
        while i < old.len() && j < new.len() {
            if old[i] == new[j] {
                (kept_old[i], kept_new[j]) = (true, true);
                (i, j) = (i + 1, j + 1);
                continue;
            }
            let inserted = new[j..]
                .iter()
                .take(LOOKAHEAD)
                .position(|command| *command == old[i]);
            let removed = old[i..]
                .iter()
                .take(LOOKAHEAD)
                .position(|command| *command == new[j]);
            match (inserted, removed) {
                (Some(inserted), Some(removed)) if removed < inserted => i += removed,
                (Some(inserted), _) => j += inserted,
                (None, Some(removed)) => i += removed,
                (None, None) => (i, j) = (i + 1, j + 1),
            }
        }
        self.unkept(old, &kept_old, origin);
        self.unkept(new, &kept_new, origin);
    }

    /// Adds the `commands` not `kept`, and all inside the layers those open. What a mask
    /// holds reaches all its enclosing layer drew before it.
    fn unkept(&mut self, commands: &[RenderCommand], kept: &[bool], origin: Vec2) {
        let mut layers = vec![Layer::default()];
        for (command, kept) in commands.iter().zip(kept) {
            let enclosing = layers.last().copied().unwrap_or_default();
            let changed = !kept || enclosing.changed;
            let masks = matches!(command, RenderCommand::PushMaskLayer(_));
            let area = match (enclosing.masked, masks) {
                (true, _) => enclosing.reach.0,
                (false, true) => enclosing.drawn.0,
                (false, false) => command.bounds(),
            }
            .map(|area| area.intersect(enclosing.clip))
            .filter(|area| area.area() > 0.);
            if command.opens() {
                let clip = command.bounds().filter(|_| !masks).unwrap_or(EVERYWHERE);
                layers.push(Layer {
                    changed,
                    clip: enclosing.clip.intersect(clip),
                    masked: enclosing.masked || masks,
                    reach: if masks {
                        enclosing.drawn
                    } else {
                        enclosing.reach
                    },
                    drawn: Region::default(),
                });
            } else if matches!(command, RenderCommand::PopLayer) && layers.len() > 1 {
                let closed = layers.pop().unwrap_or_default();
                if let Some((top, drawn)) = layers.last_mut().zip(closed.drawn.0) {
                    top.drawn.add(drawn);
                }
            } else if let Some((top, area)) = layers.last_mut().zip(area) {
                top.drawn.add(area);
            }
            if let Some(area) = area.filter(|_| changed) {
                self.add(area + origin);
            }
        }
    }

    /// Adds all `chunk` paints.
    fn everything(&mut self, chunk: &ShellRasterChunk) {
        let commands = &chunk.scene.commands;
        self.unkept(
            commands,
            &vec![false; commands.len()],
            chunk.bounds.origin().to_vec2(),
        );
    }

    fn commands<'a>(
        &mut self,
        commands: impl IntoIterator<Item = &'a RenderCommand>,
        origin: Vec2,
    ) {
        for bounds in commands.into_iter().filter_map(Bounds::bounds) {
            self.add(bounds + origin);
        }
    }

    /// Adds the areas of the entries only one of `old` and `new` holds, by `old_area` and
    /// `new_area`.
    fn changed<T: PartialEq>(
        &mut self,
        old: &[T],
        new: &[T],
        old_area: impl Fn(&T) -> Rect,
        new_area: impl Fn(&T) -> Rect,
    ) {
        for entry in old.iter().filter(|entry| !new.contains(entry)) {
            self.add(old_area(entry));
        }
        for entry in new.iter().filter(|entry| !old.contains(entry)) {
            self.add(new_area(entry));
        }
    }

    /// The whole pixels of the region within `viewport`, widened for antialiasing.
    fn within(self, viewport: Rect) -> Option<Rect> {
        let region = self.0?.inflate(2., 2.).expand().intersect(viewport);
        (region.area() > 0.).then_some(region)
    }
}

impl Bounds for RenderCommand {
    fn bounds(&self) -> Option<Rect> {
        let (transform, area) = match self {
            Self::PushLayer(layer) => (layer.transform, layer.clip.bounding_box()),
            Self::PushClipLayer(clip) => (clip.transform, clip.clip.bounding_box()),
            Self::PushMaskLayer(_) => return Some(EVERYWHERE),
            Self::PopLayer => return None,
            Self::Fill(fill) => (fill.transform, fill.shape.bounding_box()),
            Self::Stroke(stroke) => {
                let reach = stroke.style.width * stroke.style.miter_limit.max(1.) / 2.;
                (
                    stroke.transform,
                    stroke.shape.bounding_box().inflate(reach, reach),
                )
            }
            Self::GlyphRun(run) => {
                let reach = f64::from(run.font_size) * 2.;
                let origins = run.glyphs.iter().map(|glyph| {
                    let origin = kurbo::Point::new(f64::from(glyph.x), f64::from(glyph.y));
                    Rect::from_points(origin, origin)
                });
                let area = origins.reduce(|area, origin| area.union(origin))?;
                (run.transform, area.inflate(reach, reach))
            }
            Self::BoxShadow(shadow) => {
                let reach = shadow.spread.abs() + shadow.std_dev * 3.;
                let area = shadow.box_shape.rect + shadow.offset;
                (shadow.transform, area.inflate(reach, reach))
            }
        };
        Some(transform.transform_rect_bbox(area))
    }

    fn opens(&self) -> bool {
        matches!(
            self,
            Self::PushLayer(_) | Self::PushClipLayer(_) | Self::PushMaskLayer(_)
        )
    }
}

impl Cull for anyrender::Scene {
    fn culled(&self, region: Rect) -> Self {
        let mut skipped = 0usize;
        let mut commands = Vec::new();
        for command in &self.commands {
            let pushes = command.opens();
            if skipped > 0 {
                let pops = matches!(command, RenderCommand::PopLayer);
                skipped = skipped + usize::from(pushes) - usize::from(pops);
                continue;
            }
            if command
                .bounds()
                .is_some_and(|bounds| !bounds.overlaps(region))
            {
                skipped = usize::from(pushes);
                continue;
            }
            commands.push(command.clone());
        }
        Self {
            tolerance: self.tolerance,
            commands,
        }
    }
}
