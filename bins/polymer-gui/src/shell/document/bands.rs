//! Splits a painted document into chrome bands and game-view placements.
//!
//! Blitz lays the shell document out, but guest frames must not go through a 2D
//! renderer: they are already GPU textures and the compositor samples them
//! directly. So the paint pass forwards everything to real scenes except the
//! nodes standing in for game views, which are recorded as rectangles instead.
//!
//! A game view is written as `<tracked-surface src="N">`, which Polymer
//! exposes to Blitz as a
//! [`CustomPaint`] carrying the source id and the laid-out box. That is the
//! same escape hatch a GPU backend uses to place externally-rendered content in
//! a document, and it is fail-safe here: a backend that does not recognise a
//! custom paint draws nothing rather than something wrong.
//!
//! One chrome image would not be enough: a game view can have chrome both under
//! and over it, as the handheld bezel does when it sits on top of a fullscreen
//! view. So each view starts a new *band*, and the compositor stacks
//! band, view, band, view, … to reproduce the document's paint order. Bands are
//! separate scenes, so the layer stack open at a switch is closed on the band
//! being left and reopened on the band being entered — otherwise a clip
//! established before a game view would stop applying after it.

use anyrender::{
    AntiAliasing, BoxShadowKind, Filter, Glyph, GlyphPixelSnap, MaskMode, NonUniformRoundedRect,
    NormalizedCoord, Paint, PaintRef, PaintScene, RenderContext, filters::FilterEffect,
    recording::RenderCommand,
};
use kurbo::{Affine, BezPath, Rect, Shape, Stroke, Vec2};
use peniko::{BlendMode, Color, Fill, FontData, ImageBrush, ImageQuality, StyleRef};
use std::{collections::HashMap, sync::Arc};

use super::{image_levels::ImageLevels, native_filter::NativeFilter};
use style::{
    properties::generated::longhands::object_fit::computed_value::T as ObjectFit,
    values::computed::position::Position,
};

/// Curve tolerance for flattening a clip shape so it can be replayed. Well
/// below a pixel, so a replayed clip is indistinguishable from the original.
const CLIP_TOLERANCE: f64 = 0.05;

/// Compositing group ids for isolated layers, disjoint from tracked-surface
/// source ids.
const ISOLATED_GROUP: u64 = 1 << 63;

/// Compositing group ids for layers whose backdrop blur is applied by the
/// native compositor, disjoint from isolated and tracked-surface ids.
const BACKDROP_GROUP: u64 = 1 << 62;

const FILTER_GROUP: u64 = 1 << 61;

/// Computed CSS properties the GPU compositor needs for a game view.
#[derive(Debug, Clone, PartialEq)]
pub struct GameViewStyle {
    pub object_fit: ObjectFit,
    pub object_position: Position,
}

pub use polymer_composition::{CompositionFilter, CompositionShadowStyle};

/// Where one game view landed, and which chrome band it is drawn over.
#[derive(Debug, Clone, PartialEq)]
pub struct GamePlacement {
    /// Blitz DOM node whose custom paint produced this placement.
    pub node_id: Option<blitz_dom::NodeId>,
    /// The `src` of the `<tracked-surface>`, naming which tracked render target
    /// belongs in this box.
    pub source_id: u64,
    pub rect: Rect,
    /// Conservative physical-pixel clip accumulated from every open paint
    /// layer. Non-rectangular paths are represented by their transformed
    /// bounding rectangle because the native compositor consumes rectangles.
    pub clipping: Option<Rect>,
    /// Corner radius, in physical pixels, applied by the merged GPU
    /// compositor to the guest texture.
    pub corner_radius: f32,
    /// CSS image sizing and alignment resolved for this tracked surface.
    ///
    /// The painter only gives custom paints their box and source id, so this is
    /// populated from the DOM immediately after painting.
    pub style: Option<GameViewStyle>,
    /// Effective opacity of the open Blitz layer stack.
    pub opacity: f32,
    /// Index of the band painted immediately below this view. The view is
    /// composited above that band and below the next one.
    pub band: usize,
    /// Nearest retained paint layer shared with this view. Chrome fragments
    /// carrying the same id can move independently from unrelated content.
    pub group: Option<u64>,
    /// Enclosing `<tracked-surface-group>`, in the same space as `rect`.
    pub surface_group: Option<crate::shell::protocol::SurfaceGroupBounds>,
}

pub struct BandFragment {
    pub band: usize,
    pub group: Option<u64>,
    /// Tight viewport-space bounds of a promoted paint group. Root chrome has
    /// no finite owner and remains a full-viewport fragment.
    pub bounds: Option<Rect>,
    pub scene: anyrender::Scene,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompositingGroup {
    pub id: u64,
    pub parent: Option<u64>,
    pub bounds: Rect,
    pub opacity: f32,
    pub shadow: Option<CompositionShadowStyle>,
    pub backdrop_blur: Option<f32>,
    pub filter: Option<CompositionFilter>,
}

pub struct CompositingOutput {
    pub fragments: Vec<BandFragment>,
    pub groups: Vec<CompositingGroup>,
}

#[derive(Clone, Copy)]
enum CommandMeta {
    Push(u64),
    Pop,
    Draw,
}

/// A clip layer left open across a band switch.
struct OpenLayer {
    id: u64,
    fill: Fill,
    blend: Option<BlendMode>,
    alpha: f32,
    transform: Affine,
    clip: BezPath,
    filter: Option<Arc<Filter>>,
    backdrop_filter: Option<Arc<Filter>>,
}

/// Routes a document's paint into a series of chrome bands, diverting
/// game-view fills into [`GamePlacement`]s.
pub struct BandedScene<'a, S> {
    bands: &'a mut Vec<S>,
    placements: &'a mut Vec<GamePlacement>,
    images: &'a mut ImageLevels,
    current: usize,
    stack: Vec<OpenLayer>,
    next_layer_id: u64,
    command_meta: Vec<Vec<CommandMeta>>,
    /// Paint-layer id to stable retained-compositor id. Embedded surface ids
    /// are stable for the lifetime of an emulator layout even when unrelated
    /// paint commands are inserted earlier in the document.
    promoted_layers: HashMap<u64, u64>,
    /// Paint-order ordinal of the next isolated layer, for embedded surfaces
    /// that share a source with another placement.
    next_isolated_group: u64,
    /// Paint-order ordinal of the next natively blurred layer.
    next_backdrop_group: u64,
    /// Compositing group id to the standard deviation of its backdrop blur.
    /// Guest frames are not part of any chrome scene, so only the native
    /// compositor can sample them beneath a `backdrop-filter`.
    backdrop_blurs: HashMap<u64, f32>,
    next_filter_group: u64,
    native_filters: HashMap<u64, NativeFilter>,
}

impl<'a, S: PaintScene + Default> BandedScene<'a, S> {
    pub fn new(
        bands: &'a mut Vec<S>,
        placements: &'a mut Vec<GamePlacement>,
        images: &'a mut ImageLevels,
    ) -> Self {
        if bands.is_empty() {
            bands.push(S::default());
        }
        let band_count = bands.len();
        Self {
            bands,
            placements,
            images,
            current: 0,
            stack: Vec::new(),
            next_layer_id: 1,
            command_meta: (0..band_count).map(|_| Vec::new()).collect(),
            promoted_layers: HashMap::new(),
            next_isolated_group: 0,
            next_backdrop_group: 0,
            backdrop_blurs: HashMap::new(),
            next_filter_group: 0,
            native_filters: HashMap::new(),
        }
    }

    /// How many bands actually received content.
    pub fn bands_used(&self) -> usize {
        self.current + 1
    }

    fn band(&mut self) -> &mut S {
        &mut self.bands[self.current]
    }

    fn record(&mut self, meta: CommandMeta) {
        self.command_meta[self.current].push(meta);
    }

    /// Closes the open layer stack on the band being left and reopens it on the
    /// next one, so clipping carries across the seam.
    fn isolated_group(&mut self) -> u64 {
        let group = ISOLATED_GROUP | self.next_isolated_group;
        self.next_isolated_group += 1;
        group
    }

    fn advance_band(&mut self) {
        if self.current + 1 >= self.bands.len() {
            self.bands.push(S::default());
            self.command_meta.push(Vec::new());
        }
        for _ in 0..self.stack.len() {
            self.bands[self.current].pop_layer();
            self.command_meta[self.current].push(CommandMeta::Pop);
        }
        self.current += 1;
        let (bands, stack) = (&mut *self.bands, &self.stack);
        for layer in stack {
            if let Some(blend) = layer.blend {
                bands[self.current].push_layer(
                    layer.fill,
                    blend,
                    layer.alpha,
                    layer.transform,
                    &layer.clip,
                    layer.filter.clone(),
                    layer.backdrop_filter.clone(),
                );
            } else {
                bands[self.current].push_clip_layer(layer.fill, layer.transform, &layer.clip);
            }
            self.command_meta[self.current].push(CommandMeta::Push(layer.id));
        }
    }
}

impl BandedScene<'_, anyrender::Scene> {
    /// Splits each paint band into contiguous retained fragments. The deepest
    /// paint layer enclosing a tracked surface becomes an independent owner;
    /// unrelated chrome in the same z band remains in separate WUC visuals.
    pub fn take_compositing_output(&mut self) -> CompositingOutput {
        struct Builder {
            group: Option<u64>,
            bounds: Option<Rect>,
            scene: anyrender::Scene,
            stack: Vec<(u64, RenderCommand)>,
        }

        impl Builder {
            fn close(mut self, output: &mut Vec<(Option<u64>, Option<Rect>, anyrender::Scene)>) {
                for _ in 0..self.stack.len() {
                    self.scene.commands.push(RenderCommand::PopLayer);
                }
                output.push((self.group, self.bounds, self.scene));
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

        let mut fragments = Vec::new();
        let mut groups = HashMap::<u64, CompositingGroup>::new();
        for band in 0..self.bands_used() {
            let scene = &mut self.bands[band];
            let commands = std::mem::take(&mut scene.commands);
            let metadata = std::mem::take(&mut self.command_meta[band]);
            debug_assert_eq!(commands.len(), metadata.len());
            // Blitz paints an element's outset shadow immediately before the
            // clip layer that owns its background and descendants. Carry that
            // shadow with a promoted layer so WUC moves both together.
            let mut prelude_owner = HashMap::new();
            let mut native_shadows = HashMap::new();
            let mut group_bounds = HashMap::new();
            let mut source_groups = Vec::<Option<u64>>::new();
            for (index, meta) in metadata.iter().enumerate() {
                match meta {
                    CommandMeta::Push(id) => {
                        if let Some(&group_id) = self.promoted_layers.get(id) {
                            let (transform, clip) = match &commands[index] {
                                RenderCommand::PushLayer(layer) => (layer.transform, &layer.clip),
                                RenderCommand::PushClipLayer(layer) => {
                                    (layer.transform, &layer.clip)
                                }
                                _ => unreachable!("push metadata must describe a push command"),
                            };
                            let halo = self
                                .native_filters
                                .get(&group_id)
                                .and_then(|filter| filter.layer.as_ref())
                                .map_or(0.0, |filter| 3.0 * f64::from(filter.blur()));
                            let bounds = transform
                                .transform_rect_bbox(clip.bounding_box())
                                .inflate(halo, halo);
                            group_bounds.insert(group_id, bounds);
                            groups.entry(group_id).or_insert_with(|| CompositingGroup {
                                id: group_id,
                                parent: source_groups.iter().rev().find_map(|group| *group),
                                bounds,
                                // The layer command remains in the Vello chunk for now, so
                                // group opacity stays neutral until effect layers are emitted
                                // separately from raster content.
                                opacity: 1.0,
                                shadow: self
                                    .native_filters
                                    .get(&group_id)
                                    .and_then(|filter| filter.shadow),
                                backdrop_blur: self.backdrop_blurs.get(&group_id).copied(),
                                filter: self
                                    .native_filters
                                    .get(&group_id)
                                    .and_then(|filter| filter.layer.clone()),
                            });
                            source_groups.push(Some(group_id));
                        } else {
                            source_groups.push(None);
                        }
                        if let Some(&group_id) = self.promoted_layers.get(id)
                            && let Some(shadow) = (0..index)
                                .rev()
                                .find(|candidate| matches!(metadata[*candidate], CommandMeta::Draw))
                            && matches!(
                                &commands[shadow],
                                RenderCommand::BoxShadow(command) if command.kind != BoxShadowKind::Inset
                            )
                        {
                            prelude_owner.insert(shadow, group_id);
                            let RenderCommand::BoxShadow(shadow_command) = &commands[shadow] else {
                                unreachable!("the shadow command was checked above")
                            };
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
                                    group_bounds.insert(group_id, group.bounds);
                                }
                                continue;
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
                                    (shadow_transform[4] - layer_transform[4]
                                        + shadow_command.offset.x)
                                        as f32,
                                    (shadow_transform[5] - layer_transform[5]
                                        + shadow_command.offset.y)
                                        as f32,
                                ],
                                blur_radius: (shadow_command.std_dev * 2.0).max(0.0) as f32,
                                color,
                            };
                            native_shadows.insert(group_id, style);
                            if let Some(group) = groups.get_mut(&group_id) {
                                group.shadow = Some(style);
                            }
                        }
                    }
                    CommandMeta::Pop => {
                        source_groups.pop();
                    }
                    CommandMeta::Draw => {}
                }
            }
            let mut source_stack = Vec::<(u64, RenderCommand)>::new();
            let mut runs = Vec::new();
            let mut builder = None::<Builder>;
            for (index, (command, meta)) in commands.into_iter().zip(metadata).enumerate() {
                match meta {
                    CommandMeta::Push(id) => source_stack.push((id, command)),
                    CommandMeta::Pop => {
                        source_stack.pop();
                    }
                    CommandMeta::Draw => {
                        let group = prelude_owner.get(&index).copied().or_else(|| {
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
                            builder.close(&mut runs);
                        }
                        let builder = builder.get_or_insert_with(|| Builder {
                            group,
                            bounds: group.and_then(|group| group_bounds.get(&group).copied()),
                            scene: anyrender::Scene::with_tolerance(scene.tolerance),
                            stack: Vec::new(),
                        });
                        builder.reconcile(&source_stack);
                        // A compositor-owned shadow follows the retained visual
                        // through translation without repainting or leaving old
                        // blurred pixels in the swapchain.
                        if !native_shadows
                            .get(&group.unwrap_or_default())
                            .is_some_and(|_| prelude_owner.contains_key(&index))
                        {
                            builder.scene.commands.push(command);
                        }
                    }
                }
            }
            if let Some(builder) = builder {
                builder.close(&mut runs);
            }
            fragments.extend(runs.into_iter().map(|(group, bounds, scene)| BandFragment {
                band,
                group,
                bounds,
                scene,
            }));
        }
        let mut groups = groups.into_values().collect::<Vec<_>>();
        groups.sort_by_key(|group| group.id);
        CompositingOutput { fragments, groups }
    }
}

impl<S> RenderContext for BandedScene<'_, S> {}

impl<S: PaintScene + Default> PaintScene for BandedScene<'_, S> {
    fn reset(&mut self) {
        self.placements.clear();
        self.stack.clear();
        self.current = 0;
        self.next_layer_id = 1;
        self.next_isolated_group = 0;
        self.next_backdrop_group = 0;
        self.next_filter_group = 0;
        self.promoted_layers.clear();
        self.backdrop_blurs.clear();
        self.native_filters.clear();
        for metadata in &mut self.command_meta {
            metadata.clear();
        }
        for band in self.bands.iter_mut() {
            band.reset();
        }
    }

    fn push_layer(
        &mut self,
        fill: Fill,
        blend: impl Into<BlendMode>,
        alpha: f32,
        transform: Affine,
        clip: &impl Shape,
        filter: Option<Arc<Filter>>,
        backdrop_filter: Option<Arc<Filter>>,
    ) {
        let blend = blend.into();
        let clip = clip.into_path(CLIP_TOLERANCE);
        let id = self.next_layer_id;
        self.next_layer_id += 1;
        let blur = backdrop_filter.as_ref().and_then(|filter| {
            filter.nodes().iter().find_map(|node| match &node.effect {
                FilterEffect::GaussianBlur(blur) => Some(blur.std_deviation_x),
                _ => None,
            })
        });
        let backdrop_filter = if let Some(blur) = blur {
            let group = BACKDROP_GROUP | self.next_backdrop_group;
            self.next_backdrop_group += 1;
            self.promoted_layers.insert(id, group);
            self.backdrop_blurs.insert(group, blur.max(0.0));
            None
        } else {
            backdrop_filter
        };
        let filter = match filter.as_deref().and_then(NativeFilter::from_filter) {
            Some(native) => {
                let group = *self
                    .promoted_layers
                    .entry(id)
                    .or_insert(FILTER_GROUP | self.next_filter_group);
                self.next_filter_group += 1;
                self.native_filters.insert(group, native);
                None
            }
            None => filter,
        };
        self.band().push_layer(
            fill,
            blend,
            alpha,
            transform,
            &clip,
            filter.clone(),
            backdrop_filter.clone(),
        );
        self.stack.push(OpenLayer {
            id,
            fill,
            blend: Some(blend),
            alpha,
            transform,
            clip,
            filter,
            backdrop_filter,
        });
        self.record(CommandMeta::Push(id));
    }

    fn push_clip_layer(&mut self, fill: Fill, transform: Affine, clip: &impl Shape) {
        let clip = clip.into_path(CLIP_TOLERANCE);
        let id = self.next_layer_id;
        self.next_layer_id += 1;
        self.band().push_clip_layer(fill, transform, &clip);
        self.stack.push(OpenLayer {
            id,
            fill,
            blend: None,
            alpha: 1.0,
            transform,
            clip,
            filter: None,
            backdrop_filter: None,
        });
        self.record(CommandMeta::Push(id));
    }

    fn push_mask_layer(
        &mut self,
        fill: Fill,
        mode: MaskMode,
        transform: Affine,
        clip: &impl Shape,
    ) {
        let clip = clip.into_path(CLIP_TOLERANCE);
        let id = self.next_layer_id;
        self.next_layer_id += 1;
        self.band().push_mask_layer(fill, mode, transform, &clip);
        self.stack.push(OpenLayer {
            id,
            fill,
            blend: None,
            alpha: 1.0,
            transform,
            clip,
            filter: None,
            backdrop_filter: None,
        });
        self.record(CommandMeta::Push(id));
    }

    fn pop_layer(&mut self) {
        self.stack.pop();
        self.band().pop_layer();
        self.record(CommandMeta::Pop);
    }

    fn stroke<'a>(
        &mut self,
        style: &Stroke,
        transform: Affine,
        brush: impl Into<PaintRef<'a>>,
        brush_transform: Option<Affine>,
        shape: &impl Shape,
        anti_aliasing: AntiAliasing,
    ) {
        self.band().stroke(
            style,
            transform,
            brush,
            brush_transform,
            shape,
            anti_aliasing,
        );
        self.record(CommandMeta::Draw);
    }

    fn fill<'a>(
        &mut self,
        style: Fill,
        transform: Affine,
        brush: impl Into<PaintRef<'a>>,
        brush_transform: Option<Affine>,
        shape: &impl Shape,
        anti_aliasing: AntiAliasing,
    ) {
        let brush = brush.into();
        if let Paint::Resource(resource) = brush {
            // The guest frame belongs here. Leave the pixels untouched so the
            // compositor can draw the texture into the hole, and start a new
            // band so anything painted afterwards lands above it.
            let clipping = self
                .stack
                .iter()
                .map(|layer| {
                    layer
                        .transform
                        .transform_rect_bbox(layer.clip.bounding_box())
                })
                .reduce(|current, next| current.intersect(next));
            let source_id = resource.image.into_ffi();
            let shared = self
                .placements
                .iter()
                .any(|placement| placement.group == Some(source_id));
            let enclosing = self
                .stack
                .last()
                .and_then(|layer| self.promoted_layers.get(&layer.id).copied())
                .filter(|group| {
                    self.placements
                        .iter()
                        .any(|placement| placement.group == Some(*group))
                });
            let group = match (self.stack.is_empty(), enclosing, shared) {
                (true, _, _) => None,
                (false, Some(group), _) => Some(group),
                (false, None, true) => Some(self.isolated_group()),
                (false, None, false) => Some(source_id),
            };
            self.placements.push(GamePlacement {
                node_id: None,
                source_id,
                rect: transform.transform_rect_bbox(shape.bounding_box()),
                clipping,
                corner_radius: 0.0,
                style: None,
                opacity: self.stack.iter().map(|layer| layer.alpha).product(),
                band: self.current,
                group,
                surface_group: None,
            });
            if let (Some(layer), Some(group)) = (self.stack.last(), group)
                && let Some(previous) = self.promoted_layers.insert(layer.id, group)
            {
                if let Some(blur) = self.backdrop_blurs.remove(&previous) {
                    self.backdrop_blurs.insert(group, blur);
                }
                if let Some(native) = self.native_filters.remove(&previous) {
                    self.native_filters.insert(group, native);
                }
            }
            self.advance_band();
            return;
        }
        if let Paint::Image(image) = &brush
            && image.sampler.quality != ImageQuality::Low
            && !image.image.data.data().is_empty()
            && let Some((reduced, stretch)) = self
                .images
                .reduce(image.image, transform * brush_transform.unwrap_or_default())
        {
            let reduced = ImageBrush {
                image: &reduced,
                sampler: image.sampler.with_quality(ImageQuality::High),
            };
            self.band().fill(
                style,
                transform,
                reduced,
                Some(brush_transform.unwrap_or_default() * stretch),
                shape,
                anti_aliasing,
            );
            self.record(CommandMeta::Draw);
            return;
        }
        self.band().fill(
            style,
            transform,
            brush,
            brush_transform,
            shape,
            anti_aliasing,
        );
        self.record(CommandMeta::Draw);
    }

    fn draw_glyphs<'a, 'b: 'a>(
        &'b mut self,
        font: &'a FontData,
        font_size: f32,
        pixel_snap: GlyphPixelSnap,
        normalized_coords: &'a [NormalizedCoord],
        embolden: Vec2,
        style: impl Into<StyleRef<'a>>,
        brush: impl Into<PaintRef<'a>>,
        brush_alpha: f32,
        transform: Affine,
        glyph_transform: Option<Affine>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
        anti_aliasing: AntiAliasing,
    ) {
        self.record(CommandMeta::Draw);
        self.bands[self.current].draw_glyphs(
            font,
            font_size,
            pixel_snap,
            normalized_coords,
            embolden,
            style,
            brush,
            brush_alpha,
            transform,
            glyph_transform,
            glyphs,
            anti_aliasing,
        );
    }

    fn draw_box_shadow(
        &mut self,
        transform: Affine,
        box_shape: &NonUniformRoundedRect,
        offset: Vec2,
        spread: f64,
        std_dev: f64,
        color: Color,
        kind: BoxShadowKind,
    ) {
        self.band()
            .draw_box_shadow(transform, box_shape, offset, spread, std_dev, color, kind);
        self.record(CommandMeta::Draw);
    }
}
