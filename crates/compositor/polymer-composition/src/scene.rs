use kurbo::Rect;
use polymer_renderer::SurfaceContent;

/// A complete shell raster/visual publication. Layout metadata stays with its caller.
pub struct CompositionScene {
    pub revision: u64,
    pub raster_chunks: Vec<ShellRasterChunk>,
    pub composition_groups: Vec<ShellCompositionGroup>,
    pub width: u32,
    pub height: u32,
    /// Image mip chains from earlier generations are evicted.
    pub mip_generation: u64,
    pub captures: Vec<ShellCapture>,
}

/// Shell content painted off screen for shader samplers to read, keyed by the
/// element it was painted from.
#[derive(Clone)]
pub struct ShellCapture {
    pub key: u64,
    pub scene: anyrender::Scene,
    pub width: u32,
    pub height: u32,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompositionShadowStyle {
    pub offset: [f32; 2],
    pub blur_radius: f32,
    pub color: [u8; 4],
}
/// Logical captured content; its native resource is owned by the backend.
#[derive(Clone, PartialEq)]
pub struct SurfaceLayer {
    pub connection: u64,
    pub instance: u32,
    pub parent: Option<u64>,
    pub z_order: i32,
    pub placement: SurfaceContent,
}
/// Captured streams stitched into one group swapchain, in group-local pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurfaceGroupLayout {
    pub extent: polymer_renderer::Extent,
    pub members: Vec<SurfaceGroupMember>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceGroupMember {
    pub connection: u64,
    pub rectangle: polymer_renderer::layout::Rect,
    pub corner_radius: f32,
    pub placement: SurfaceContent,
}

#[derive(Clone)]
pub struct ShellRasterChunk {
    pub id: RasterChunkId,
    pub projection: Option<RasterProjection>,
    pub scene: std::sync::Arc<anyrender::Scene>,
    pub bounds: Rect,
    pub z_order: i32,
    pub group: Option<u64>,
}

/// Stable identity for one raster leaf within a retained compositor owner.
/// Root chrome and each promoted stacking context have independent ordinal
/// spaces, so unrelated group insertion does not churn existing WUC visuals.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct RasterChunkId {
    pub owner: Option<u64>,
    pub ordinal: u32,
}

/// Group ids of a secondary window's content carry its window in these bits.
/// Window 0 is the main window and leaves ids unchanged.
pub const WINDOW_SHIFT: u32 = 54;
const WINDOW_MASK: u64 = 0x3f << WINDOW_SHIFT;

/// A group id of `window`'s content.
pub fn in_window(id: u64, window: u8) -> u64 {
    id | u64::from(window) << WINDOW_SHIFT
}

/// The group every root of a secondary window's content is parented to,
/// presented in that window rather than the main one.
pub fn window_root(window: u8) -> u64 {
    in_window(0, window)
}

/// The window whose root `group` is, if it is one.
pub fn root_window(group: u64) -> Option<u8> {
    (group & !WINDOW_MASK == 0 && group != 0).then(|| window_of(group))
}

/// The window a group id belongs to.
pub fn window_of(group: u64) -> u8 {
    ((group & WINDOW_MASK) >> WINDOW_SHIFT) as u8
}

impl RasterChunkId {
    pub fn window(&self) -> u8 {
        self.owner.map_or(0, window_of)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RasterProjection(pub [[f64; 3]; 3]);

#[derive(Clone, Debug, PartialEq)]
pub struct RasterChunkLayout {
    pub projection: Option<RasterProjection>,
    pub id: RasterChunkId,
    pub bounds: Rect,
    pub z_order: i32,
    pub group: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompositionProjection {
    pub rows: [[f64; 3]; 3],
    pub clip: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompositionTrack {
    pub start: std::time::Instant,
    pub duration: f64,
    pub offset: f64,
    pub curve: [f64; 4],
    pub property: CompositionProperty,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CompositionProperty {
    Opacity([f64; 2]),
    Translation([[f64; 2]; 2]),
    Scale([f64; 2], [f64; 2]),
}

impl CompositionProperty {
    pub fn apply(self, progress: f64, transform: &mut kurbo::Affine, opacity: &mut f32) {
        if let Self::Opacity([a, b]) = self {
            *opacity *= (a + (b - a) * progress).clamp(0., 1.) as f32;
        } else if let Some(delta) = self.transform(progress) {
            *transform *= delta;
        }
    }

    pub fn transform(self, t: f64) -> Option<kurbo::Affine> {
        use kurbo::Affine;
        match self {
            Self::Translation([[x, y], [u, v]]) => {
                Some(Affine::translate((x + (u - x) * t, y + (v - y) * t)))
            }
            Self::Scale([a, b], [x, y]) => Some(
                Affine::translate((x, y))
                    * Affine::scale(a + (b - a) * t)
                    * Affine::translate((-x, -y)),
            ),
            Self::Opacity(_) => None,
        }
    }
}

impl CompositionTrack {
    pub fn progress(&self) -> f64 {
        self.progress_at(std::time::Instant::now())
    }

    pub fn progress_at(&self, now: std::time::Instant) -> f64 {
        (self.offset + now.saturating_duration_since(self.start).as_secs_f64() / self.duration)
            .clamp(0., 1.)
    }

    pub fn sample_at(&self, now: std::time::Instant) -> f64 {
        let [x1, y1, x2, y2] = self.curve;
        let x = self.progress_at(now);
        if x1 == y1 && x2 == y2 || x == 0. || x == 1. {
            return x;
        }
        let bezier = |t: f64, a, b| 3. * (1. - t) * t * ((1. - t) * a + t * b) + t * t * t;
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..20 {
            let t = (lo + hi) * 0.5;
            if bezier(t, x1, x2) < x {
                lo = t
            } else {
                hi = t
            }
        }
        bezier((lo + hi) * 0.5, y1, y2)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShellCompositionGroup {
    pub id: u64,
    pub parent: Option<u64>,
    /// Maps the group's own space, which its bounds, chunks, surfaces and child groups
    /// are in, to its parent's.
    pub transform: kurbo::Affine,
    pub projection: Option<CompositionProjection>,
    pub bounds: Rect,
    pub z_order: i32,
    pub opacity: f32,
    /// How the group mixes with what lies beneath it.
    pub blend: peniko::Mix,
    /// Whether the group moves or fades on its own, as `will-change` hints, even while its
    /// transform is the identity and its opacity full.
    pub hinted: bool,
    pub animations: Vec<CompositionTrack>,
    pub shadow: Option<CompositionShadowStyle>,
    pub backdrop_blur: Option<BackdropBlur>,
    pub filter: Option<CompositionFilter>,
}

/// A blur the native compositor applies to everything beneath a group's
/// bounds, rounded to the group's border radius. Both are in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackdropBlur {
    pub deviation: f32,
    pub radius: f32,
    pub glass: Option<NativeGlass>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeGlass {
    pub style: GlassStyle,
    pub tint: Option<[f32; 4]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassStyle {
    Regular,
    Clear,
}

/// A platform menu for a shell `<select>` marked `data-native-liquid-glass`,
/// opened under `bounds`, in physical pixels of `window`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeControl {
    pub window: u8,
    pub node: u64,
    pub bounds: Rect,
    pub items: Vec<String>,
    /// Encoded image bytes for each item that has an icon.
    pub icons: Vec<Option<std::sync::Arc<[u8]>>>,
    pub selected: Option<usize>,
}

/// The user changed a native control: picked a menu item, or set a widget's value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeControlEvent {
    pub window: u8,
    pub node: u64,
    pub value: NativeControlValue,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NativeControlValue {
    Item(usize),
    Number(f64),
}

/// A platform control standing in for a shell element, in physical pixels of
/// its window, shown only within `clip`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWidget {
    pub node: u64,
    pub bounds: Rect,
    pub clip: Rect,
    pub kind: NativeWidgetKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NativeWidgetKind {
    Switch { on: bool },
    Slider { value: f64, min: f64, max: f64 },
}

/// CSS filter functions the compositor applies to a group, in CSS order.
#[derive(Clone, Debug, PartialEq)]
pub struct CompositionFilter {
    pub steps: Vec<CompositionFilterStep>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CompositionFilterStep {
    /// Standard deviation of a Gaussian blur.
    Blur(f32),
    ColorMatrix([f32; 20]),
}

impl CompositionFilter {
    /// The standard deviation of every blur step combined.
    pub fn blur(&self) -> f32 {
        self.steps
            .iter()
            .map(|step| match step {
                CompositionFilterStep::Blur(deviation) => deviation * deviation,
                CompositionFilterStep::ColorMatrix(_) => 0.0,
            })
            .sum::<f32>()
            .sqrt()
    }
}
