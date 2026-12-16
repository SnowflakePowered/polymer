use super::placeholder::{PlaceholderBacking, WidgetPlaceholder};
use blitz_dom::CopyStyleGetters as _;
use blitz_dom::node::{ComputedStyles, Widget};
use peniko::ImageData;
use polymer_glass::{GlassImages, GlassParams};
use style::Atom;
use style::values::computed::{BorderCornerRadius, CSSPixelLength};

struct GlassBacking;

impl PlaceholderBacking for GlassBacking {
    type Params = GlassParams;

    fn create(params: Self::Params, width: u32, height: u32) -> ImageData {
        GlassImages::placeholder(params, width, height)
    }

    fn update(image: &ImageData, params: Self::Params) {
        GlassImages::update(image, params);
    }

    fn release(image: &ImageData) {
        GlassImages::release(image);
    }
}

#[derive(Default)]
pub(super) struct LiquidGlassWidget {
    placeholder: WidgetPlaceholder<GlassBacking>,
}

impl LiquidGlassWidget {
    pub(super) const TAG: &str = "liquid-glass";

    fn property(styles: &ComputedStyles, name: &str, fallback: f32) -> f32 {
        styles
            .custom_properties()
            .get_for_cssom(&Atom::from(name))
            .and_then(|value| value.to_variable_value().css.trim().parse().ok())
            .unwrap_or(fallback)
    }

    fn params(styles: &ComputedStyles, width: u32, scale: f64) -> GlassParams {
        let border = styles.get_border();
        let radius = |corner: &BorderCornerRadius| {
            corner
                .0
                .width
                .0
                .resolve(CSSPixelLength::new(width as f32))
                .px()
                * scale as f32
        };
        let radii = [
            radius(&border.border_top_left_radius),
            radius(&border.border_top_right_radius),
            radius(&border.border_bottom_right_radius),
            radius(&border.border_bottom_left_radius),
        ];
        let pixels = |name, fallback| Self::property(styles, name, fallback) * scale as f32;
        GlassParams {
            radii,
            bend: Self::property(styles, "liquid-glass-bend", 0.5),
            dispersion: Self::property(styles, "liquid-glass-dispersion", 0.2),
            tint: Self::property(styles, "liquid-glass-tint", 0.2),
            rim: Self::property(styles, "liquid-glass-rim", 0.5),
            frost: pixels("liquid-glass-frost", 12.0),
            saturation: Self::property(styles, "liquid-glass-saturation", 1.5),
            brightness: Self::property(styles, "liquid-glass-brightness", 1.0),
            tone: Self::property(styles, "liquid-glass-tone", 0.12),
            lens: pixels("liquid-glass-lens", 14.0),
            refracts: Self::property(styles, "liquid-glass-refract", 1.0) > 0.0,
            clear: Self::property(styles, "liquid-glass-clear", 0.0) > 0.0,
            tint_color: (Self::property(styles, "liquid-glass-tinted", 0.0) > 0.0).then(|| {
                *styles
                    .clone_color()
                    .to_color_space(style::color::ColorSpace::Srgb)
                    .raw_components()
            }),
        }
    }
}

impl Widget for LiquidGlassWidget {
    fn paint(
        &mut self,
        _render_ctx: &mut dyn anyrender::RenderContext,
        styles: &ComputedStyles,
        width: u32,
        height: u32,
        scale: f64,
    ) -> anyrender::Scene {
        let params = Self::params(styles, width, scale);
        self.placeholder.paint_filled(width, height, scale, params)
    }
}
