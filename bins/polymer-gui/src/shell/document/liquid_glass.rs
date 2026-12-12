use anyrender::PaintScene as _;
use blitz_dom::CopyStyleGetters as _;
use blitz_dom::node::{ComputedStyles, Widget};
use peniko::{ImageData, ImageQuality};
use polymer_glass::{GlassImages, GlassParams};
use style::Atom;
use style::values::computed::{BorderCornerRadius, CSSPixelLength};

/// `<liquid-glass>`: refracts the chrome painted beneath it, styled through
/// `border-radius` and `--liquid-glass-*` custom properties.
#[derive(Default)]
pub(super) struct LiquidGlassWidget {
    placeholder: Option<ImageData>,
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

    fn release(&mut self) {
        if let Some(image) = self.placeholder.take() {
            GlassImages::release(&image);
        }
    }
}

impl Drop for LiquidGlassWidget {
    fn drop(&mut self) {
        self.release();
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
        let mut scene = anyrender::Scene::new();
        let pixels = |length: u32| ((f64::from(length) * scale).ceil() as u32).max(1);
        let size = (pixels(width), pixels(height));
        let params = Self::params(styles, width, scale);
        match &self.placeholder {
            Some(image) if (image.width, image.height) == size => {
                GlassImages::update(image, params);
            }
            _ => {
                self.release();
                self.placeholder = Some(GlassImages::placeholder(params, size.0, size.1));
            }
        }
        if let Some(image) = &self.placeholder {
            let brush = peniko::ImageBrush::new(image.clone()).with_quality(ImageQuality::Medium);
            scene.draw_image(
                brush.as_ref(),
                kurbo::Affine::scale_non_uniform(
                    f64::from(width) / f64::from(size.0),
                    f64::from(height) / f64::from(size.1),
                ),
            );
        }
        scene
    }
}
