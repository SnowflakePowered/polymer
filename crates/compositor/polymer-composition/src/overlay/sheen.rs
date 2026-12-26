use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Vec2};
use std::f32::consts::FRAC_PI_2;

const ARC_STEPS: u8 = 6;
const SPAN_STEPS: u8 = 32;
const HALO_RINGS: i8 = 8;

/// Light laid over a rounded rectangle.
pub(super) struct Sheen<'a> {
    pub painter: &'a Painter,
    pub rect: Rect,
    pub rounding: f32,
}

impl Sheen<'_> {
    /// The curved highlight of a glossy button, with a brighter lower edge.
    pub fn gloss(&self, color: Color32) {
        let edge = 1.0 / self.rect.height();
        self.fill(color, |x| {
            let across = (x * 2.0 - 1.0).abs() / 1.24;
            let curve = 0.4 * (1.0 - across * across).sqrt();
            [
                (0.0, 1.12 - 0.56 * across),
                (curve, 0.57),
                (curve + edge, 0.14),
                (0.6, 0.16),
                (1.0, 0.44),
            ]
        });
    }

    /// Light along the top and bottom edges, strongest in the middle.
    pub fn edges(&self, color: Color32) {
        self.fill(color, |x| {
            let across = (x * 2.0 - 1.0).abs();
            let light = |y: f32| (1.0 - across.hypot(y / 0.45)).max(0.0);
            [0.0, 0.15, 0.3, 0.45, 0.55, 0.7, 0.85, 1.0].map(|y: f32| (y, light(y.min(1.0 - y))))
        });
    }

    /// Light spreading both ways from the outline.
    pub fn halo(&self, color: Color32) {
        if color.a() == 0 {
            return;
        }
        let reach = self.rect.height() * 0.24;
        let mut mesh = Mesh::default();
        for ring in -HALO_RINGS..=HALO_RINGS {
            let distance = f32::from(ring) / f32::from(HALO_RINGS);
            let fade = 1.0 - distance.abs();
            let light = color.gamma_multiply(fade * fade);
            let outline = self.outline(distance * reach);
            let count = outline.len() as u32;
            for (index, point) in (0..count).zip(outline) {
                let vertex = mesh.vertices.len() as u32;
                mesh.colored_vertex(point, light);
                if ring > -HALO_RINGS {
                    let next = vertex - index + (index + 1) % count;
                    mesh.add_triangle(vertex - count, next - count, vertex);
                    mesh.add_triangle(next - count, next, vertex);
                }
            }
        }
        self.painter.add(Shape::mesh(mesh));
    }

    /// The outline moved outwards by `offset`, with the same number of points for any offset.
    fn outline(&self, offset: f32) -> Vec<Pos2> {
        let radius = (self.radius() + offset).max(0.0);
        let inner = self.rect.expand(offset - radius);
        [
            (inner.right_bottom(), 0.0),
            (inner.left_bottom(), 1.0),
            (inner.left_top(), 2.0),
            (inner.right_top(), 3.0),
        ]
        .into_iter()
        .flat_map(|(centre, quarter)| {
            (0..=ARC_STEPS).map(move |step| {
                let turn = quarter + f32::from(step) / f32::from(ARC_STEPS);
                centre + Vec2::angled(turn * FRAC_PI_2) * radius
            })
        })
        .collect()
    }

    fn radius(&self) -> f32 {
        self.rounding.min(self.rect.size().min_elem() / 2.0)
    }

    /// Shades each column by the weights `stops` gives for its position, both as fractions of the size.
    fn fill<const N: usize>(&self, color: Color32, stops: impl Fn(f32) -> [(f32, f32); N]) {
        if color.a() == 0 {
            return;
        }
        let mut mesh = Mesh::default();
        for (column, (x, inset)) in self.columns().into_iter().enumerate() {
            let fraction = (x - self.rect.left()) / self.rect.width();
            for (row, (y, weight)) in stops(fraction).into_iter().enumerate() {
                let y = (self.rect.top() + y * self.rect.height())
                    .clamp(self.rect.top() + inset, self.rect.bottom() - inset);
                let vertex = mesh.vertices.len() as u32;
                mesh.colored_vertex(Pos2::new(x, y), color.gamma_multiply(weight.min(1.0)));
                if column > 0 && row > 0 {
                    let left = vertex - N as u32;
                    mesh.add_triangle(left - 1, left, vertex - 1);
                    mesh.add_triangle(left, vertex, vertex - 1);
                }
            }
        }
        self.painter.add(Shape::mesh(mesh));
    }

    /// Positions across the rectangle, with how far its corners cut in at each.
    fn columns(&self) -> Vec<(f32, f32)> {
        let radius = self.radius();
        let arc = (0..ARC_STEPS).map(|step| {
            let (sin, cos) = (f32::from(step) / f32::from(ARC_STEPS) * FRAC_PI_2).sin_cos();
            (radius * (1.0 - cos), radius * (1.0 - sin))
        });
        let span = self.rect.width() - 2.0 * radius;
        arc.clone()
            .map(|(x, inset)| (self.rect.left() + x, inset))
            .chain((0..=SPAN_STEPS).map(|step| {
                let x = radius + span * f32::from(step) / f32::from(SPAN_STEPS);
                (self.rect.left() + x, 0.0)
            }))
            .chain(arc.rev().map(|(x, inset)| (self.rect.right() - x, inset)))
            .collect()
    }
}
