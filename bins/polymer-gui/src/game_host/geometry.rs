use super::*;

#[derive(Clone, PartialEq)]
pub(super) struct SurfaceGeometry {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) pointer_events: bool,
    pub(super) z_index: i32,
    pub(super) group: Option<u64>,
    pub(super) corner_radius: f32,
    pub(super) style: Option<GameViewStyle>,
    pub(super) opacity: f32,
    pub(super) surface_group: Option<SurfaceGroupGeometry>,
    /// The shell element painting this geometry.
    pub(super) node: u64,
}

/// The `<tracked-surface-group>` box around a tracked surface, in window pixels.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct SurfaceGroupGeometry {
    pub(super) id: u64,
    pub(super) bounds: Rect,
    pub(super) parent: Option<u64>,
}

impl SurfaceGeometry {
    pub(super) const fn hidden() -> Self {
        Self {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            pointer_events: false,
            z_index: 1,
            group: None,
            corner_radius: 0.0,
            style: None,
            opacity: 1.0,
            surface_group: None,
            node: 0,
        }
    }
}

pub(crate) fn fit_surface_content(
    rectangle: Rect,
    source: Extent,
    style: Option<&GameViewStyle>,
    opacity: f32,
) -> SurfaceContent {
    let mut content = SurfaceContent::fill(rectangle);
    content.opacity = if opacity.is_finite() {
        opacity.clamp(0.0, 1.0)
    } else {
        1.0
    };
    if rectangle.is_empty() || source.is_empty() {
        return content;
    }
    let Some(style) = style else {
        return content;
    };
    let container_width = f64::from(rectangle.width);
    let container_height = f64::from(rectangle.height);
    let fitted = crate::shell::document::FittedBox::compute(
        (container_width, container_height),
        (f64::from(source.width), f64::from(source.height)),
        style.object_fit,
        &style.object_position,
    );
    let container_left = rectangle.x as f32;
    let container_top = rectangle.y as f32;
    let container_right = container_left + rectangle.width as f32;
    let container_bottom = container_top + rectangle.height as f32;
    let object_left = container_left + fitted.x as f32;
    let object_top = container_top + fitted.y as f32;
    let object_width = fitted.width as f32;
    let object_height = fitted.height as f32;
    let draw_left = object_left.max(container_left).min(container_right);
    let draw_top = object_top.max(container_top).min(container_bottom);
    let draw_right = (object_left + object_width)
        .min(container_right)
        .max(container_left);
    let draw_bottom = (object_top + object_height)
        .min(container_bottom)
        .max(container_top);
    content.destination = [draw_left, draw_top, draw_right, draw_bottom];
    if draw_right > draw_left && draw_bottom > draw_top {
        content.source = [
            ((draw_left - object_left) / object_width).clamp(0.0, 1.0),
            ((draw_top - object_top) / object_height).clamp(0.0, 1.0),
            ((draw_right - object_left) / object_width).clamp(0.0, 1.0),
            ((draw_bottom - object_top) / object_height).clamp(0.0, 1.0),
        ];
    }
    content
}

pub(crate) const fn rotated_extent(width: u32, height: u32, quarter_turns: u8) -> (u32, u32) {
    if quarter_turns % 2 == 1 {
        (height, width)
    } else {
        (width, height)
    }
}

pub(super) const fn normalized_quarter_turns(rotation: i32) -> u8 {
    rotation.rem_euclid(4) as u8
}
