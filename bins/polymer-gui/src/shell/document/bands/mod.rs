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
    NormalizedCoord, Paint, PaintRef, PaintScene, RegisterResourceError, RegisterResourceErrorKind,
    RenderContext, ResourceId, filters::FilterEffect,
};
use kurbo::{Affine, BezPath, Rect, Shape, Stroke, Vec2};
use peniko::{BlendMode, Color, Compose, Fill, FontData, ImageBrush, ImageQuality, Mix, StyleRef};
use std::{any::Any, collections::HashMap, sync::Arc};

use super::{image_levels::ImageLevels, native_filter::NativeFilter};

mod compositing;
mod projection;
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

const GLASS_GROUP: u64 = BACKDROP_GROUP | 1 << 53;

/// Compositing group ids for images that repaint on their own, so each
/// rasterizes in a chunk of its own size instead of with the page around it.
const DYNAMIC_GROUP: u64 = 1 << 60;

/// Compositing group ids for `will-change: transform` elements, painted in their own
/// space and moved by the compositor, keyed by node.
pub(super) const TRANSFORM_GROUP: u64 = DYNAMIC_GROUP | 1 << 53;

/// Compositing group ids for screen-blended layers, which the compositor mixes with what
/// lies beneath them, since that may be in another chunk.
const MIX_GROUP: u64 = DYNAMIC_GROUP | 1 << 52;

const PROJECTED_GROUP: u64 = DYNAMIC_GROUP | 1 << 51;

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
    pub projection: Option<blitz_dom::Projection>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompositingGroup {
    pub id: u64,
    pub parent: Option<u64>,
    pub transform: Affine,
    pub projection: Option<polymer_composition::CompositionProjection>,
    pub bounds: Rect,
    pub opacity: f32,
    pub blend: Mix,
    pub hinted: bool,
    pub shadow: Option<CompositionShadowStyle>,
    pub backdrop_blur: Option<polymer_composition::BackdropBlur>,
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
    masked: bool,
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
    backdrop_blurs: HashMap<u64, polymer_composition::BackdropBlur>,
    next_filter_group: u64,
    next_mix_group: u64,
    native_filters: HashMap<u64, NativeFilter>,
    isolating: bool,
    projected: HashMap<usize, (BandFragment, CompositingGroup)>,
    scale: f64,
    /// Compositing group id to the transform from its own space to its parent's, and the
    /// opacity and mix it is composited with.
    transforms: HashMap<u64, (Affine, f32, Mix)>,
    projections: HashMap<u64, polymer_composition::CompositionProjection>,
    /// The group the next clip layer opens, offered by the painter just before it.
    composited: Option<(u64, (Affine, f32, Mix))>,
}

impl<'a, S: PaintScene + Default> BandedScene<'a, S> {
    pub fn new(
        bands: &'a mut Vec<S>,
        placements: &'a mut Vec<GamePlacement>,
        images: &'a mut ImageLevels,
        scale: f64,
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
            next_mix_group: 0,
            native_filters: HashMap::new(),
            isolating: false,
            projected: HashMap::new(),
            scale,
            transforms: HashMap::new(),
            projections: HashMap::new(),
            composited: None,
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

impl<S> BandedScene<'_, S> {
    /// Whether a layer open since the innermost group painted in its own space blends or
    /// filters, so a group opened now could not be composited on its own.
    fn mixing(&self) -> bool {
        let local = self
            .stack
            .iter()
            .rposition(|layer| {
                self.promoted_layers
                    .get(&layer.id)
                    .is_some_and(|group| self.transforms.contains_key(group))
            })
            .map_or(0, |depth| depth + 1);
        self.stack[local..].iter().any(|layer| {
            layer
                .blend
                .is_some_and(|blend| blend != BlendMode::default())
                || layer.filter.is_some()
                || layer.backdrop_filter.is_some()
        })
    }
}

impl<S> RenderContext for BandedScene<'_, S> {
    fn try_register_custom_resource(
        &mut self,
        resource: Box<dyn Any>,
    ) -> Result<ResourceId, RegisterResourceError> {
        let layer = resource
            .downcast::<blitz_paint::CompositedLayer>()
            .map_err(|_| RegisterResourceErrorKind::UnsupportedResourceKind)?;
        if self.mixing() {
            return Err(RegisterResourceErrorKind::UnsupportedResourceKind.into());
        }
        let blend = Some(layer.blend.mix)
            .filter(|mix| {
                layer.blend.compose == Compose::SrcOver && matches!(mix, Mix::Normal | Mix::Screen)
            })
            .ok_or(RegisterResourceErrorKind::UnsupportedResourceKind)?;
        self.composited = Some((
            TRANSFORM_GROUP | layer.node.as_u64(),
            (layer.transform, layer.opacity, blend),
        ));
        Ok(ResourceId::new())
    }
}

impl<S: PaintScene + Default> PaintScene for BandedScene<'_, S> {
    fn reset(&mut self) {
        self.placements.clear();
        self.projected.clear();
        self.stack.clear();
        self.current = 0;
        self.next_layer_id = 1;
        self.next_isolated_group = 0;
        self.next_backdrop_group = 0;
        self.next_filter_group = 0;
        self.next_mix_group = 0;
        self.promoted_layers.clear();
        self.backdrop_blurs.clear();
        self.native_filters.clear();
        self.transforms.clear();
        self.projections.clear();
        self.composited = None;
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
        let mut blend = blend.into();
        let mut alpha = alpha;
        let clip = clip.into_path(CLIP_TOLERANCE);
        let id = self.next_layer_id;
        self.next_layer_id += 1;
        if blend == BlendMode::new(Mix::Screen, Compose::SrcOver)
            && filter.is_none()
            && backdrop_filter.is_none()
            && !self.mixing()
        {
            let group = MIX_GROUP | self.next_mix_group;
            self.next_mix_group += 1;
            self.promoted_layers.insert(id, group);
            self.transforms
                .insert(group, (Affine::IDENTITY, alpha, Mix::Screen));
            (blend, alpha) = (BlendMode::default(), 1.0);
        }
        let blur = backdrop_filter.as_ref().and_then(|filter| {
            filter.nodes().iter().find_map(|node| match &node.effect {
                FilterEffect::GaussianBlur(blur) => Some(polymer_composition::BackdropBlur {
                    deviation: blur.std_deviation_x.max(0.0),
                    radius: 0.0,
                    glass: None,
                }),
                _ => None,
            })
        });
        let backdrop_filter = if let Some(blur) = blur {
            let group = BACKDROP_GROUP | self.next_backdrop_group;
            self.next_backdrop_group += 1;
            self.promoted_layers.insert(id, group);
            self.backdrop_blurs.insert(group, blur);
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
            masked: false,
            filter,
            backdrop_filter,
        });
        self.record(CommandMeta::Push(id));
    }

    fn push_clip_layer(&mut self, fill: Fill, transform: Affine, clip: &impl Shape) {
        let clip = clip.into_path(CLIP_TOLERANCE);
        let id = self.next_layer_id;
        self.next_layer_id += 1;
        if let Some((group, composited)) = self.composited.take() {
            self.promoted_layers.insert(id, group);
            self.transforms.insert(group, composited);
        }
        self.band().push_clip_layer(fill, transform, &clip);
        self.stack.push(OpenLayer {
            id,
            fill,
            blend: None,
            alpha: 1.0,
            transform,
            clip,
            masked: false,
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
            masked: true,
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
        if !self.isolating
            && let Paint::Image(image) = &brush
            && self.images.is_dynamic(image.image)
        {
            self.promoted_layers
                .insert(self.next_layer_id, DYNAMIC_GROUP | self.next_layer_id);
            self.push_clip_layer(Fill::NonZero, transform, shape);
            self.isolating = true;
            self.fill(
                style,
                transform,
                brush,
                brush_transform,
                shape,
                anti_aliasing,
            );
            self.isolating = false;
            self.pop_layer();
            return;
        }
        if let Paint::Image(image) = &brush
            && let Some(params) = polymer_glass::GlassImages::params(image.image)
            && let Some((layer, group)) =
                self.stack.iter().rev().find_map(|layer| {
                    Some(layer.id).zip(self.promoted_layers.get(&layer.id).copied())
                })
            && let Some(mut blur) = self.backdrop_blurs.remove(&group)
        {
            let group = GLASS_GROUP | image.image.data.id() & ((1 << 53) - 1);
            self.promoted_layers.insert(layer, group);
            let scale = (transform * brush_transform.unwrap_or_default()).as_coeffs()[0].abs();
            blur.radius = params.radii[0] * scale as f32;
            blur.glass = Some(polymer_composition::NativeGlass {
                style: if params.clear {
                    polymer_composition::GlassStyle::Clear
                } else {
                    polymer_composition::GlassStyle::Regular
                },
                tint: params.tint_color,
            });
            self.backdrop_blurs.insert(group, blur);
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
