use anyrender::{
    Filter,
    filters::{FilterColorSpace, FilterEffect},
};

const IDENTITY: [f32; 20] = [
    1.0, 0.0, 0.0, 0.0, 0.0, //
    0.0, 1.0, 0.0, 0.0, 0.0, //
    0.0, 0.0, 1.0, 0.0, 0.0, //
    0.0, 0.0, 0.0, 1.0, 0.0,
];

#[derive(Clone, Copy)]
pub(super) struct ColorFilter(pub [f32; 20]);

impl ColorFilter {
    pub(super) fn from_filter(filter: &Filter) -> Option<Self> {
        let mut combined = Self(IDENTITY);
        for node in filter.nodes() {
            let FilterEffect::ColorMatrix(next) = &node.effect else {
                return None;
            };
            if node.color_space != FilterColorSpace::Srgb {
                return None;
            }
            combined = combined.then(&next.0);
        }
        (combined.0 != IDENTITY).then_some(combined)
    }

    fn then(self, next: &[f32; 20]) -> Self {
        let mut out = [0.0; 20];
        for row in 0..4 {
            for column in 0..5 {
                let carried = (0..4)
                    .map(|k| next[row * 5 + k] * self.0[k * 5 + column])
                    .sum::<f32>();
                out[row * 5 + column] = carried + if column == 4 { next[row * 5 + 4] } else { 0.0 };
            }
        }
        Self(out)
    }
}
