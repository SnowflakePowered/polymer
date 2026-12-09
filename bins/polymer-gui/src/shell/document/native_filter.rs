use anyrender::{
    Filter,
    filters::{FilterColorSpace, FilterEffect},
};
use polymer_composition::{CompositionFilter, CompositionFilterStep, CompositionShadowStyle};

const IDENTITY: [f32; 20] = [
    1.0, 0.0, 0.0, 0.0, 0.0, //
    0.0, 1.0, 0.0, 0.0, 0.0, //
    0.0, 0.0, 1.0, 0.0, 0.0, //
    0.0, 0.0, 0.0, 1.0, 0.0,
];

#[derive(Clone)]
pub(super) struct NativeFilter {
    pub layer: Option<CompositionFilter>,
    pub shadow: Option<CompositionShadowStyle>,
}

impl NativeFilter {
    pub(super) fn from_filter(filter: &Filter) -> Option<Self> {
        let mut steps = Vec::<CompositionFilterStep>::new();
        let mut shadow = None;
        for node in filter.nodes() {
            if shadow.is_some() {
                return None;
            }
            match &node.effect {
                FilterEffect::ColorMatrix(next) if node.color_space == FilterColorSpace::Srgb => {
                    match steps.last_mut() {
                        Some(CompositionFilterStep::ColorMatrix(matrix)) => {
                            *matrix = Self::then(matrix, &next.0);
                        }
                        _ => steps.push(CompositionFilterStep::ColorMatrix(next.0)),
                    }
                }
                FilterEffect::GaussianBlur(blur) => {
                    let deviation = blur.std_deviation_x.max(blur.std_deviation_y);
                    match steps.last_mut() {
                        Some(CompositionFilterStep::Blur(current)) => {
                            *current = current.hypot(deviation);
                        }
                        _ => steps.push(CompositionFilterStep::Blur(deviation)),
                    }
                }
                FilterEffect::DropShadow(drop) => {
                    shadow = Some(CompositionShadowStyle {
                        offset: [drop.dx, drop.dy],
                        blur_radius: (drop.std_deviation_x * 2.0).max(0.0),
                        color: drop.color.to_rgba8().to_u8_array(),
                    });
                }
                _ => return None,
            }
        }
        steps.retain(|step| match step {
            CompositionFilterStep::Blur(deviation) => *deviation > 0.0,
            CompositionFilterStep::ColorMatrix(matrix) => *matrix != IDENTITY,
        });
        let layer = (!steps.is_empty()).then_some(CompositionFilter { steps });
        (layer.is_some() || shadow.is_some()).then_some(Self { layer, shadow })
    }

    fn then(current: &[f32; 20], next: &[f32; 20]) -> [f32; 20] {
        let mut out = [0.0; 20];
        for row in 0..4 {
            for column in 0..5 {
                let carried = (0..4)
                    .map(|k| next[row * 5 + k] * current[k * 5 + column])
                    .sum::<f32>();
                out[row * 5 + column] = carried + if column == 4 { next[row * 5 + 4] } else { 0.0 };
            }
        }
        out
    }
}
