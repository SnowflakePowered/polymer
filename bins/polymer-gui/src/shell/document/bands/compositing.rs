use super::{BandFragment, BandedScene, CommandMeta, CompositingGroup, CompositingOutput};
use anyrender::PaintScene;
use anyrender::{BoxShadowKind, recording::RenderCommand};
use kurbo::{Affine, Rect, Shape};
use peniko::{BlendMode, Fill, Mix};
use polymer_composition::CompositionProjection;
use polymer_composition::CompositionShadowStyle;
use std::collections::HashMap;

pub(super) struct FragmentBuilder {
    group: Option<u64>,
    bounds: Option<Rect>,
    scene: anyrender::Scene,
    stack: Vec<usize>,
    slot: Option<usize>,
}

#[derive(Default)]
struct BandOwnership {
    prelude_owner: HashMap<usize, u64>,
    native_shadows: HashMap<u64, CompositionShadowStyle>,
    group_bounds: HashMap<u64, Rect>,
}

impl FragmentBuilder {
    fn close(mut self, band: usize, output: &mut Vec<BandFragment>) {
        for _ in 0..self.stack.len() {
            self.scene.commands.push(RenderCommand::PopLayer);
        }
        let fragment = BandFragment {
            band,
            group: self.group,
            bounds: self.bounds,
            scene: self.scene,
            projection: None,
        };
        match self.slot {
            Some(slot) => output[slot] = fragment,
            None => output.push(fragment),
        }
    }

    fn park(mut self, band: usize, output: &mut Vec<BandFragment>) -> Self {
        if self.slot.is_none() {
            self.slot = Some(output.len());
            output.push(BandFragment {
                band,
                group: None,
                bounds: None,
                scene: anyrender::Scene::with_tolerance(self.scene.tolerance),
                projection: None,
            });
        }
        self
    }

    pub(super) fn draw_bounds(command: &RenderCommand) -> Option<Rect> {
        match command {
            RenderCommand::Fill(fill) => Some(
                fill.transform
                    .transform_rect_bbox(fill.shape.bounding_box()),
            ),
            RenderCommand::Stroke(stroke) => Some(
                stroke.transform.transform_rect_bbox(
                    stroke
                        .shape
                        .bounding_box()
                        .inflate(stroke.style.width, stroke.style.width),
                ),
            ),
            RenderCommand::GlyphRun(run) => {
                let em = f64::from(run.font_size);
                let points = run.glyphs.iter().map(|glyph| {
                    Rect::new(
                        f64::from(glyph.x),
                        f64::from(glyph.y),
                        f64::from(glyph.x),
                        f64::from(glyph.y),
                    )
                });
                let extent = points.reduce(|left, right| left.union(right))?;
                let extent = Rect::new(
                    extent.x0 - 0.25 * em,
                    extent.y0 - 1.2 * em,
                    extent.x1 + 1.25 * em,
                    extent.y1 + 0.5 * em,
                );
                Some(run.transform.transform_rect_bbox(extent))
            }
            RenderCommand::BoxShadow(shadow) => {
                let reach = shadow.spread + 3.0 * shadow.std_dev + shadow.offset.hypot();
                Some(
                    shadow
                        .transform
                        .transform_rect_bbox(shadow.box_shape.bounding_box().inflate(reach, reach)),
                )
            }
            _ => None,
        }
    }

    fn encloses(&self, command: &RenderCommand) -> bool {
        let (Some(bounds), RenderCommand::PushClipLayer(clip)) = (self.bounds, command) else {
            return false;
        };
        let [_, skew_y, skew_x, ..] = clip.transform.as_coeffs();
        let rect = clip.clip.bounding_box();
        skew_y == 0.0
            && skew_x == 0.0
            && (clip.clip.area().abs() - rect.area()).abs() < 1e-3
            && clip
                .transform
                .transform_rect_bbox(rect)
                .contains_rect(bounds)
    }

    fn reconcile(&mut self, desired: &[&(usize, RenderCommand)]) {
        let common = self
            .stack
            .iter()
            .zip(desired)
            .take_while(|(left, (right, _))| *left == right)
            .count();
        for _ in common..self.stack.len() {
            self.scene.commands.push(RenderCommand::PopLayer);
        }
        self.stack.truncate(common);
        for (index, command) in &desired[common..] {
            self.scene.commands.push(command.clone());
            self.stack.push(*index);
        }
    }
}

impl BandedScene<'_, anyrender::Scene> {
    pub fn paint_document(
        &mut self,
        document: &mut blitz_dom::BaseDocument,
        width: u32,
        height: u32,
    ) {
        let project = if cfg!(target_os = "android") {
            Self::project_android
        } else {
            Self::project
        };
        blitz_paint::paint_scene_with_projections(
            self, document, 1.0, width, height, 0, 0, project,
        );
        if !self.projections.is_empty()
            && (!self.placements.is_empty() || !self.backdrop_blurs.is_empty())
        {
            self.reset();
            blitz_paint::paint_scene(self, document, 1.0, width, height, 0, 0);
        }
    }

    fn project_android(&mut self, layer: blitz_paint::ProjectedLayer) {
        let Some(clip) = self.projection_clip(layer.viewport) else {
            blitz_paint::ProjectedLayer::paint(self, layer);
            return;
        };
        if layer.scene.commands.iter().any(|command| {
            matches!(command, RenderCommand::PushLayer(layer)
                if layer.backdrop_filter.is_some() || layer.blend != BlendMode::default())
        }) {
            blitz_paint::ProjectedLayer::paint(self, layer);
            return;
        }
        if clip.is_zero_area() || layer.scene.commands.is_empty() {
            return;
        }
        let group = super::PROJECTED_GROUP | layer.node_id.as_u64();
        self.projections.insert(
            group,
            CompositionProjection {
                rows: layer.projection.rows,
                clip,
            },
        );
        self.composited = Some((group, (Affine::IDENTITY, 1.0, Mix::Normal)));
        self.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &layer.bounds);
        for command in layer.scene.commands {
            self.band().commands.push(command);
            self.record(CommandMeta::Draw);
        }
        self.pop_layer();
    }

    fn projection_clip(&self, viewport: Rect) -> Option<Rect> {
        self.stack.iter().try_fold(viewport, |clip, layer| {
            let [_, yx, xy, ..] = layer.transform.as_coeffs();
            let bounds = layer.clip.bounding_box();
            if layer.masked
                || layer
                    .blend
                    .is_some_and(|blend| blend != BlendMode::default())
                || layer.filter.is_some()
                || layer.backdrop_filter.is_some()
                || self.promoted_layers.contains_key(&layer.id)
                || yx != 0.0
                || xy != 0.0
                || (layer.clip.area().abs() - bounds.area()).abs() > 1e-3
            {
                return None;
            }
            Some(clip.intersect(layer.transform.transform_rect_bbox(bounds)))
        })
    }

    /// Splits each paint band into contiguous retained fragments. The deepest
    /// paint layer enclosing a tracked surface becomes an independent owner;
    /// unrelated chrome in the same z band remains in separate WUC visuals.
    pub fn take_compositing_output(&mut self) -> CompositingOutput {
        let mut fragments = Vec::new();
        let mut groups = HashMap::<u64, CompositingGroup>::new();
        for band in 0..self.bands_used() {
            let tolerance = self.bands[band].tolerance;
            let commands = std::mem::take(&mut self.bands[band].commands);
            let metadata = std::mem::take(&mut self.command_meta[band]);
            debug_assert_eq!(commands.len(), metadata.len());
            let ownership = self.band_ownership(&commands, &metadata, &mut groups);
            self.split_band(
                band,
                tolerance,
                commands,
                metadata,
                &ownership,
                &mut fragments,
            );
            if let Some((fragment, group)) = self.projected.remove(&band) {
                fragments.push(fragment);
                groups.insert(group.id, group);
            }
        }
        let mut groups = groups.into_values().collect::<Vec<_>>();
        groups.sort_by_key(|group| group.id);
        CompositingOutput { fragments, groups }
    }

    fn band_ownership(
        &self,
        commands: &[RenderCommand],
        metadata: &[CommandMeta],
        groups: &mut HashMap<u64, CompositingGroup>,
    ) -> BandOwnership {
        // Blitz paints an element's outset shadow immediately before the
        // clip layer that owns its background and descendants. Carry that
        // shadow with a promoted layer so WUC moves both together.
        let mut ownership = BandOwnership::default();
        let mut source_groups = Vec::<Option<u64>>::new();
        let mut alphas = Vec::<f32>::new();
        let mut drawn = HashMap::<u64, Rect>::new();
        for (index, meta) in metadata.iter().enumerate() {
            match meta {
                CommandMeta::Push(id) => {
                    let promoted = self.promoted_layers.get(id).copied();
                    if let Some(group_id) = promoted {
                        self.open_group(
                            group_id,
                            &commands[index],
                            (&source_groups, &alphas),
                            groups,
                            &mut ownership,
                        );
                    }
                    source_groups.push(promoted);
                    alphas.push(match &commands[index] {
                        RenderCommand::PushLayer(layer) => layer.alpha,
                        _ => 1.0,
                    });
                    if let Some(group_id) =
                        promoted.filter(|group| !self.transforms.contains_key(group))
                    {
                        self.claim_prelude_shadow(
                            group_id,
                            index,
                            commands,
                            metadata,
                            groups,
                            &mut ownership,
                        );
                    }
                }
                CommandMeta::Pop => {
                    alphas.pop();
                    let closed = source_groups.pop().flatten();
                    let area = closed.and_then(|group| {
                        Some(
                            self.transforms
                                .get(&group)?
                                .0
                                .transform_rect_bbox(drawn.get(&group).copied()?),
                        )
                    });
                    self.record_drawn(&source_groups, area, &mut drawn);
                }
                CommandMeta::Draw => {
                    let area = FragmentBuilder::draw_bounds(&commands[index]);
                    self.record_drawn(&source_groups, area, &mut drawn);
                }
            }
        }
        for (group, area) in drawn {
            let area = area.inflate(1.0, 1.0);
            let Some(entry) = groups.get_mut(&group) else {
                continue;
            };
            entry.bounds = match entry.bounds.is_zero_area() {
                true => area,
                false => entry.bounds.union(area),
            };
            ownership.group_bounds.insert(group, entry.bounds);
        }
        ownership
    }

    /// The depth in `source_groups` of the innermost group painted in its own space.
    fn innermost_transform(&self, source_groups: &[Option<u64>]) -> Option<usize> {
        source_groups
            .iter()
            .rposition(|group| group.is_some_and(|group| self.transforms.contains_key(&group)))
    }

    /// Adds `area` to what the innermost transformed group open in `source_groups` draws.
    fn record_drawn(
        &self,
        source_groups: &[Option<u64>],
        area: Option<Rect>,
        drawn: &mut HashMap<u64, Rect>,
    ) {
        let Some((depth, area)) = self.innermost_transform(source_groups).zip(area) else {
            return;
        };
        let Some(group) = source_groups[depth] else {
            return;
        };
        drawn
            .entry(group)
            .and_modify(|drawn| *drawn = drawn.union(area))
            .or_insert(area);
    }

    fn open_group(
        &self,
        group_id: u64,
        command: &RenderCommand,
        (source_groups, alphas): (&[Option<u64>], &[f32]),
        groups: &mut HashMap<u64, CompositingGroup>,
        ownership: &mut BandOwnership,
    ) {
        if let Some(&(transform, opacity, blend)) = self.transforms.get(&group_id) {
            let local = self
                .innermost_transform(source_groups)
                .map_or(0, |depth| depth + 1);
            groups.entry(group_id).or_insert_with(|| CompositingGroup {
                id: group_id,
                parent: source_groups.iter().rev().find_map(|group| *group),
                transform,
                projection: self.projections.get(&group_id).copied(),
                bounds: Rect::ZERO,
                opacity: opacity * alphas[local..].iter().product::<f32>(),
                blend,
                hinted: true,
                shadow: None,
                backdrop_blur: None,
                filter: None,
            });
            return;
        }
        let (transform, clip) = match command {
            RenderCommand::PushLayer(layer) => (layer.transform, &layer.clip),
            RenderCommand::PushClipLayer(layer) => (layer.transform, &layer.clip),
            _ => unreachable!("push metadata must describe a push command"),
        };
        let native_filter = self.native_filters.get(&group_id);
        let halo = native_filter
            .and_then(|filter| filter.layer.as_ref())
            .map_or(0.0, |filter| 3.0 * f64::from(filter.blur()));
        let bounds = transform
            .transform_rect_bbox(clip.bounding_box())
            .inflate(halo, halo);
        ownership.group_bounds.insert(group_id, bounds);
        groups.entry(group_id).or_insert_with(|| CompositingGroup {
            id: group_id,
            parent: source_groups.iter().rev().find_map(|group| *group),
            transform: kurbo::Affine::IDENTITY,
            projection: None,
            bounds,
            // The layer command remains in the Vello chunk for now, so
            // group opacity stays neutral until effect layers are emitted
            // separately from raster content.
            opacity: 1.0,
            blend: peniko::Mix::Normal,
            hinted: false,
            shadow: native_filter.and_then(|filter| filter.shadow),
            backdrop_blur: self.backdrop_blurs.get(&group_id).copied(),
            filter: native_filter.and_then(|filter| filter.layer.clone()),
        });
    }

    fn claim_prelude_shadow(
        &self,
        group_id: u64,
        index: usize,
        commands: &[RenderCommand],
        metadata: &[CommandMeta],
        groups: &mut HashMap<u64, CompositingGroup>,
        ownership: &mut BandOwnership,
    ) {
        let Some(shadow) = (0..index)
            .rev()
            .find(|candidate| matches!(metadata[*candidate], CommandMeta::Draw))
        else {
            return;
        };
        let RenderCommand::BoxShadow(shadow_command) = &commands[shadow] else {
            return;
        };
        if shadow_command.kind == BoxShadowKind::Inset {
            return;
        }
        ownership.prelude_owner.insert(shadow, group_id);
        if self
            .native_filters
            .get(&group_id)
            .is_some_and(|filter| filter.shadow.is_some())
        {
            let reach = shadow_command
                .offset
                .x
                .abs()
                .max(shadow_command.offset.y.abs())
                + shadow_command.spread.max(0.0)
                + 3.0 * shadow_command.std_dev;
            if let Some(group) = groups.get_mut(&group_id) {
                group.bounds = group.bounds.inflate(reach, reach);
                ownership.group_bounds.insert(group_id, group.bounds);
            }
            return;
        }
        let layer_transform = match &commands[index] {
            RenderCommand::PushLayer(layer) => layer.transform,
            RenderCommand::PushClipLayer(layer) => layer.transform,
            _ => unreachable!("push metadata must describe a push command"),
        };
        let shadow_transform = shadow_command.transform.as_coeffs();
        let layer_transform = layer_transform.as_coeffs();
        let color = shadow_command.color.to_rgba8().to_u8_array();
        let style = CompositionShadowStyle {
            offset: [
                (shadow_transform[4] - layer_transform[4] + shadow_command.offset.x) as f32,
                (shadow_transform[5] - layer_transform[5] + shadow_command.offset.y) as f32,
            ],
            blur_radius: (shadow_command.std_dev * 2.0).max(0.0) as f32,
            color,
        };
        ownership.native_shadows.insert(group_id, style);
        if let Some(group) = groups.get_mut(&group_id) {
            group.shadow = Some(style);
        }
    }

    fn split_band(
        &self,
        band: usize,
        tolerance: f64,
        commands: Vec<RenderCommand>,
        metadata: Vec<CommandMeta>,
        ownership: &BandOwnership,
        fragments: &mut Vec<BandFragment>,
    ) {
        let mut source_stack = Vec::<(u64, (usize, RenderCommand))>::new();
        let mut builder = None::<FragmentBuilder>;
        let mut parked = None::<FragmentBuilder>;
        let mut covered = Vec::<Option<Rect>>::new();
        for (index, (command, meta)) in commands.into_iter().zip(metadata).enumerate() {
            match meta {
                CommandMeta::Push(id) => source_stack.push((id, (index, command))),
                CommandMeta::Pop => {
                    source_stack.pop();
                }
                CommandMeta::Draw => {
                    let group = ownership.prelude_owner.get(&index).copied().or_else(|| {
                        source_stack
                            .iter()
                            .rev()
                            .find_map(|(id, _)| self.promoted_layers.get(id).copied())
                    });
                    let group = match (builder.as_ref(), group) {
                        (Some(open), None)
                            if open
                                .group
                                .is_some_and(|open| open & super::BACKDROP_GROUP != 0)
                                && open
                                    .bounds
                                    .zip(FragmentBuilder::draw_bounds(&command))
                                    .is_some_and(|(bounds, drawn)| bounds.contains_rect(drawn)) =>
                        {
                            open.group
                        }
                        _ => group,
                    };
                    if builder
                        .as_ref()
                        .is_some_and(|builder| builder.group != group)
                        && let Some(open) = builder.take()
                    {
                        match open.group {
                            None => {
                                if open.slot.is_none() {
                                    covered.clear();
                                }
                                parked = Some(open.park(band, fragments));
                            }
                            Some(group) => {
                                let bounds = self.projections.get(&group).map(|layer| layer.clip);
                                covered.push(bounds.or(open.bounds));
                                open.close(band, fragments);
                            }
                        }
                    }
                    if builder.is_none()
                        && group.is_none()
                        && let Some(root) = parked.take()
                    {
                        let clear = FragmentBuilder::draw_bounds(&command).is_some_and(|drawn| {
                            covered
                                .iter()
                                .all(|group| group.is_some_and(|group| !group.overlaps(drawn)))
                        });
                        if clear {
                            builder = Some(root);
                        } else {
                            root.close(band, fragments);
                        }
                    }
                    let builder = builder.get_or_insert_with(|| FragmentBuilder {
                        group,
                        bounds: group.and_then(|group| ownership.group_bounds.get(&group).copied()),
                        scene: anyrender::Scene::with_tolerance(tolerance),
                        stack: Vec::new(),
                        slot: None,
                    });
                    let local = source_stack
                        .iter()
                        .rposition(|(id, _)| {
                            self.promoted_layers
                                .get(id)
                                .is_some_and(|group| self.transforms.contains_key(group))
                        })
                        .map_or(0, |depth| depth + 1);
                    let desired = source_stack[local..]
                        .iter()
                        .map(|(_, entry)| entry)
                        .filter(|(_, command)| !builder.encloses(command))
                        .collect::<Vec<_>>();
                    builder.reconcile(&desired);
                    // A compositor-owned shadow follows the retained visual
                    // through translation without repainting or leaving old
                    // blurred pixels in the swapchain.
                    if !ownership
                        .native_shadows
                        .get(&group.unwrap_or_default())
                        .is_some_and(|_| ownership.prelude_owner.contains_key(&index))
                    {
                        builder.scene.commands.push(command);
                    }
                }
            }
        }
        if let Some(builder) = builder {
            builder.close(band, fragments);
        }
        if let Some(root) = parked {
            root.close(band, fragments);
        }
    }
}
