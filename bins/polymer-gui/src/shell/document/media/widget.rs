use super::super::placeholder::{FittedBox, PlaceholderBacking, WidgetPlaceholder};
use anyrender::PaintScene as _;
use blitz_dom::node::{ComputedStyles, ElementData, Widget};
use blitz_dom::{CopyStyleGetters, IntrinsicSizes, LocalName, NodeId};
use peniko::{ImageData, ImageQuality};
use polymer_composition::VideoImages;
use polymer_shader::{ShaderBinding, ShaderSlot};

const VIDEO_BIT: u64 = 1 << 62;

struct VideoBacking;

impl PlaceholderBacking for VideoBacking {
    type Params = u64;

    fn create(video: u64, width: u32, height: u32) -> ImageData {
        VideoImages::placeholder(video, width, height)
    }

    fn release(image: &ImageData) {
        VideoImages::release(image);
    }
}

/// A `<video>`, painted as an image the shell rasterizer fills with the
/// video's latest frame.
pub(in crate::shell::document) struct VideoWidget {
    video: u64,
    radius: f64,
    placeholder: WidgetPlaceholder<VideoBacking>,
    shader: Option<ShaderBinding>,
}

impl VideoWidget {
    const CORNER_RADIUS: &str = "data-corner-radius";

    pub(in crate::shell::document) fn new(
        node: NodeId,
        element: &ElementData,
        slot: Option<ShaderSlot>,
    ) -> Self {
        Self {
            video: Self::id(node),
            radius: Self::radius(element.attr(LocalName::from(Self::CORNER_RADIUS))),
            placeholder: WidgetPlaceholder::default(),
            shader: slot.map(ShaderBinding::new),
        }
    }

    fn radius(value: Option<&str>) -> f64 {
        value
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or_default()
            .max(0.0)
    }

    /// The id the compositor plays the video of `node` under.
    pub(in crate::shell::document) fn id(node: NodeId) -> u64 {
        VIDEO_BIT | node.as_u64()
    }
}

impl Widget for VideoWidget {
    fn attribute_changed(&mut self, name: &str, _old_value: Option<&str>, new_value: Option<&str>) {
        if name == Self::CORNER_RADIUS {
            self.radius = Self::radius(new_value);
        }
    }

    fn intrinsic_sizes(&self) -> IntrinsicSizes {
        VideoImages::size(self.video).map_or_else(IntrinsicSizes::default, |(width, height)| {
            IntrinsicSizes {
                width: Some(width as f32),
                height: Some(height as f32),
                ratio: Some(width as f32 / height.max(1) as f32),
            }
        })
    }

    fn paint(
        &mut self,
        _render_ctx: &mut dyn anyrender::RenderContext,
        styles: &ComputedStyles,
        width: u32,
        height: u32,
        scale: f64,
    ) -> anyrender::Scene {
        let mut scene = anyrender::Scene::new();
        let Some(size) = VideoImages::size(self.video) else {
            self.placeholder.release();
            if let Some(shader) = &mut self.shader {
                shader.bind(None);
            }
            return scene;
        };
        let fitted = FittedBox::compute(
            (f64::from(width), f64::from(height)),
            (f64::from(size.0), f64::from(size.1)),
            styles.clone_object_fit(),
            &styles.slow_clone_object_position(),
        );
        let shaded = self.shader.as_ref().is_some_and(ShaderBinding::is_attached);
        let pixels = |length: f64| ((length * scale).round() as u32).max(1);
        let target = if shaded {
            (pixels(fitted.width), pixels(fitted.height))
        } else {
            size
        };
        let image = self.placeholder.ensure(target, self.video).clone();
        if let Some(shader) = &mut self.shader {
            shader.bind(Some(&image));
        }
        let transform = kurbo::Affine::translate((fitted.x, fitted.y)).pre_scale_non_uniform(
            fitted.width / f64::from(target.0),
            fitted.height / f64::from(target.1),
        );
        let (width, height) = (f64::from(width), f64::from(height));
        let clip = kurbo::RoundedRect::new(0.0, 0.0, width, height, self.radius);
        scene.push_clip_layer(peniko::Fill::NonZero, kurbo::Affine::IDENTITY, &clip);
        let brush = peniko::ImageBrush::new(image).with_quality(ImageQuality::Medium);
        scene.draw_image(brush.as_ref(), transform);
        scene.pop_layer();
        scene
    }
}
