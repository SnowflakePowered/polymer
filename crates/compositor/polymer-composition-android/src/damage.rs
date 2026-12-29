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

/// How many commands ahead a command is looked for before it counts as changed, and how
/// many changed in a row make the rest of a chunk count as changed.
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

/// How much larger than the two areas together their union may be for them to be redrawn
/// as one.
const MERGED: f64 = 1.25;

/// The most areas redrawn apart.
const AREAS: usize = 4;

/// Areas to redraw, apart where that saves enough.
#[derive(Default)]
struct Areas(Vec<Rect>);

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
    /// The command moved `by`.
    fn moved(&self, by: Vec2) -> Self;
}

/// Drops the commands that cannot paint inside a region.
pub(crate) trait Cull {
    fn culled(&self, region: Rect) -> Self;
}

impl Damage {
    /// Records `scene` as drawn over everything drawn before, and returns the parts of the
    /// scene that must be redrawn: what differs, the refreshed backdrops, and fills of
    /// `animated` images.
    pub(crate) fn update(
        &mut self,
        scene: &CompositionScene,
        surfaces: &[SurfaceLayer],
        reblurred: &[u64],
        animated: impl Fn(&ImageData) -> bool,
    ) -> Vec<Rect> {
        let viewport = Rect::new(0., 0., f64::from(scene.width), f64::from(scene.height));
        let mut areas = Areas::default();
        if (self.size, self.mip_generation) != ((scene.width, scene.height), scene.mip_generation) {
            areas.add(viewport);
        }
        let groups = scene
            .composition_groups
            .iter()
            .filter(|group| window_of(group.id) == 0)
            .cloned()
            .collect::<Vec<_>>();
        let spaces = Self::spaces(&groups);
        let space = |spaces: &HashMap<u64, Affine>, group: Option<u64>| {
            group
                .and_then(|group| spaces.get(&group).copied())
                .unwrap_or_default()
        };
        for group in groups.iter().filter(|group| reblurred.contains(&group.id)) {
            areas.add(space(&spaces, Some(group.id)).transform_rect_bbox(group.bounds));
        }
        let mut chunks = HashMap::with_capacity(scene.raster_chunks.len());
        for chunk in scene
            .raster_chunks
            .iter()
            .filter(|chunk| chunk.id.window() == 0)
        {
            let mut local = Region::default();
            local.chunk(self.chunks.remove(&chunk.id).as_ref(), chunk, &animated);
            areas.include(local, space(&spaces, chunk.group));
            chunks.insert(chunk.id, chunk.clone());
        }
        for stale in self.chunks.values() {
            let mut local = Region::default();
            local.everything(stale);
            areas.include(local, space(&self.spaces, stale.group));
        }
        areas.changed(
            &self.groups,
            &groups,
            |group| space(&self.spaces, Some(group.id)).transform_rect_bbox(group.bounds),
            |group| space(&spaces, Some(group.id)).transform_rect_bbox(group.bounds),
        );
        let surface_area = |surface: &SurfaceLayer| {
            let [left, top, right, bottom] = surface.placement.destination.map(f64::from);
            Rect::new(left, top, right, bottom)
        };
        areas.changed(&self.surfaces, surfaces, surface_area, surface_area);
        *self = Self {
            size: (scene.width, scene.height),
            mip_generation: scene.mip_generation,
            chunks,
            groups,
            spaces,
            surfaces: surfaces.to_vec(),
        };
        areas.within(viewport)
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

    /// The area `chunk` paints, in its group's space.
    pub(crate) fn drawn(chunk: &ShellRasterChunk) -> Option<Rect> {
        let mut drawn = Region::default();
        drawn.everything(chunk);
        drawn.0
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

impl Areas {
    fn add(&mut self, area: Rect) {
        let mut area = area;
        while let Some(index) = self.0.iter().position(|other| {
            other.union(area).area() <= (other.area() + area.area()) * MERGED + 4096.
        }) {
            area = area.union(self.0.swap_remove(index));
        }
        self.0.push(area);
        while self.0.len() > AREAS {
            let areas = &self.0;
            let waste = |&(i, j): &(usize, usize)| {
                areas[i].union(areas[j]).area() - areas[i].area() - areas[j].area()
            };
            let Some((i, j)) = (0..areas.len())
                .flat_map(|i| (i + 1..areas.len()).map(move |j| (i, j)))
                .min_by(|a, b| waste(a).total_cmp(&waste(b)))
            else {
                break;
            };
            self.0[i] = self.0[i].union(self.0[j]);
            self.0.swap_remove(j);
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
        if old == new {
            return;
        }
        for entry in old.iter().filter(|entry| !new.contains(entry)) {
            self.add(old_area(entry));
        }
        for entry in new.iter().filter(|entry| !old.contains(entry)) {
            self.add(new_area(entry));
        }
    }

    /// Adds `local`, an area in a space `space` maps to the scene's.
    fn include(&mut self, local: Region, space: Affine) {
        if let Some(area) = local.0 {
            self.add(space.transform_rect_bbox(area));
        }
    }

    /// The whole pixels of the areas within `viewport`, widened for antialiasing.
    fn within(self, viewport: Rect) -> Vec<Rect> {
        self.0
            .into_iter()
            .map(|area| area.inflate(2., 2.).expand().intersect(viewport))
            .filter(|area| area.area() > 0.)
            .collect()
    }
}

impl Region {
    fn add(&mut self, rect: Rect) {
        self.0 = Some(self.0.map_or(rect, |region| region.union(rect)));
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
                if previous.bounds == chunk.bounds
                    && (previous.z_order, previous.group) == (chunk.z_order, chunk.group) =>
            {
                if !std::sync::Arc::ptr_eq(&previous.scene, &chunk.scene) {
                    self.diff(&previous.scene.commands, &chunk.scene.commands, origin);
                }
            }
            Some(previous)
                if (previous.z_order, previous.group) == (chunk.z_order, chunk.group) =>
            {
                let by = previous.bounds.origin() - chunk.bounds.origin();
                let moved = previous
                    .scene
                    .commands
                    .iter()
                    .map(|command| command.moved(by))
                    .collect::<Vec<_>>();
                self.diff(&moved, &chunk.scene.commands, origin);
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
        if old == new {
            return;
        }
        let (mut kept_old, mut kept_new) = (vec![false; old.len()], vec![false; new.len()]);
        let (mut twins_old, mut twins_new) = (vec![None; old.len()], vec![None; new.len()]);
        let (mut i, mut j, mut missed) = (0, 0, 0);
        while i < old.len() && j < new.len() && missed < LOOKAHEAD {
            if old[i] == new[j] {
                (kept_old[i], kept_new[j]) = (true, true);
                (twins_old[i], twins_new[j]) = (Some(j), Some(i));
                (i, j, missed) = (i + 1, j + 1, 0);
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
                (None, None) => (i, j, missed) = (i + 1, j + 1, missed + 1),
            }
        }
        Self::rehoused(old, &kept_old, &twins_old, &mut kept_new);
        Self::rehoused(new, &kept_new, &twins_new, &mut kept_old);
        self.unkept(old, &kept_old, origin);
        self.unkept(new, &kept_new, origin);
    }

    /// Stops keeping the `twins` in the other list of the `commands` inside a changed layer,
    /// since what encloses them differs.
    fn rehoused(
        commands: &[RenderCommand],
        kept: &[bool],
        twins: &[Option<usize>],
        other: &mut [bool],
    ) {
        let mut changed = vec![false];
        for ((command, kept), twin) in commands.iter().zip(kept).zip(twins) {
            let enclosing = changed.last().copied().unwrap_or_default();
            if let Some(twin) = twin.filter(|_| enclosing) {
                other[twin] = false;
            }
            if command.opens() {
                changed.push(enclosing || !kept);
            } else if matches!(command, RenderCommand::PopLayer) && changed.len() > 1 {
                changed.pop();
            }
        }
    }

    /// Adds the `commands` not `kept`, and all inside the layers those open. What a mask
    /// holds reaches all its enclosing layer drew before it.
    fn unkept(&mut self, commands: &[RenderCommand], kept: &[bool], origin: Vec2) {
        let mut layers = vec![Layer::default()];
        for (index, command) in commands.iter().enumerate() {
            let enclosing = layers.last().copied().unwrap_or_default();
            let changed = enclosing.changed || !kept.get(index).copied().unwrap_or(false);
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
        self.unkept(commands, &[], chunk.bounds.origin().to_vec2());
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

    fn moved(&self, by: Vec2) -> Self {
        let mut moved = self.clone();
        let by = Affine::translate(by);
        match &mut moved {
            Self::PushLayer(command) => command.transform = by * command.transform,
            Self::PushClipLayer(command) => command.transform = by * command.transform,
            Self::PushMaskLayer(command) => command.transform = by * command.transform,
            Self::PopLayer => {}
            Self::Stroke(command) => command.transform = by * command.transform,
            Self::Fill(command) => command.transform = by * command.transform,
            Self::GlyphRun(command) => command.transform = by * command.transform,
            Self::BoxShadow(command) => command.transform = by * command.transform,
        }
        moved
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
