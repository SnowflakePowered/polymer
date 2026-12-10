use super::{BandFragment, BandedScene, CommandMeta, CompositingGroup, CompositingOutput};
use anyrender::{BoxShadowKind, recording::RenderCommand};
use kurbo::{Rect, Shape};
use polymer_composition::CompositionShadowStyle;
use std::collections::HashMap;

struct FragmentBuilder {
    group: Option<u64>,
    bounds: Option<Rect>,
    scene: anyrender::Scene,
    stack: Vec<(u64, RenderCommand)>,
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
        output.push(BandFragment {
            band,
            group: self.group,
            bounds: self.bounds,
            scene: self.scene,
        });
    }

    fn reconcile(&mut self, desired: &[(u64, RenderCommand)]) {
        let common = self
            .stack
            .iter()
            .zip(desired)
            .take_while(|((left, _), (right, _))| left == right)
            .count();
        for _ in common..self.stack.len() {
            self.scene.commands.push(RenderCommand::PopLayer);
        }
        self.stack.truncate(common);
        for entry in &desired[common..] {
            self.scene.commands.push(entry.1.clone());
            self.stack.push(entry.clone());
        }
    }
}

impl BandedScene<'_, anyrender::Scene> {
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
        for (index, meta) in metadata.iter().enumerate() {
            match meta {
                CommandMeta::Push(id) => {
                    let promoted = self.promoted_layers.get(id).copied();
                    if let Some(group_id) = promoted {
                        self.open_group(
                            group_id,
                            &commands[index],
                            &source_groups,
                            groups,
                            &mut ownership,
                        );
                    }
                    source_groups.push(promoted);
                    if let Some(group_id) = promoted {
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
                    source_groups.pop();
                }
                CommandMeta::Draw => {}
            }
        }
        ownership
    }

    fn open_group(
        &self,
        group_id: u64,
        command: &RenderCommand,
        source_groups: &[Option<u64>],
        groups: &mut HashMap<u64, CompositingGroup>,
        ownership: &mut BandOwnership,
    ) {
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
            bounds,
            // The layer command remains in the Vello chunk for now, so
            // group opacity stays neutral until effect layers are emitted
            // separately from raster content.
            opacity: 1.0,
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
        let mut source_stack = Vec::<(u64, RenderCommand)>::new();
        let mut builder = None::<FragmentBuilder>;
        for (index, (command, meta)) in commands.into_iter().zip(metadata).enumerate() {
            match meta {
                CommandMeta::Push(id) => source_stack.push((id, command)),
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
                    if builder
                        .as_ref()
                        .is_some_and(|builder| builder.group != group)
                        && let Some(builder) = builder.take()
                    {
                        builder.close(band, fragments);
                    }
                    let builder = builder.get_or_insert_with(|| FragmentBuilder {
                        group,
                        bounds: group.and_then(|group| ownership.group_bounds.get(&group).copied()),
                        scene: anyrender::Scene::with_tolerance(tolerance),
                        stack: Vec::new(),
                    });
                    builder.reconcile(&source_stack);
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
    }
}
