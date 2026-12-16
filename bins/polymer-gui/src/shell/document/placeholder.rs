use anyrender::PaintScene as _;
use peniko::{ImageData, ImageQuality};
use polymer_banner::{Banner, BannerImages};
use std::marker::PhantomData;
use style::properties::generated::longhands::object_fit::computed_value::T as ObjectFit;
use style::values::computed::{CSSPixelLength, Position};

pub(super) trait PlaceholderBacking {
    type Params;

    fn create(params: Self::Params, width: u32, height: u32) -> ImageData;

    fn update(_image: &ImageData, _params: Self::Params) {}

    fn release(image: &ImageData);
}

pub(super) struct WidgetPlaceholder<B: PlaceholderBacking> {
    image: Option<ImageData>,
    _backing: PhantomData<B>,
}

impl<B: PlaceholderBacking> Default for WidgetPlaceholder<B> {
    fn default() -> Self {
        Self {
            image: None,
            _backing: PhantomData,
        }
    }
}

impl<B: PlaceholderBacking> Drop for WidgetPlaceholder<B> {
    fn drop(&mut self) {
        self.release();
    }
}

impl<B: PlaceholderBacking> WidgetPlaceholder<B> {
    pub(super) fn pixel_size(width: u32, height: u32, scale: f64) -> (u32, u32) {
        let pixels = |length: u32| ((f64::from(length) * scale).ceil() as u32).max(1);
        (pixels(width), pixels(height))
    }

    pub(super) fn is_some(&self) -> bool {
        self.image.is_some()
    }

    pub(super) fn release(&mut self) {
        if let Some(image) = self.image.take() {
            B::release(&image);
        }
    }

    pub(super) fn ensure(&mut self, size: (u32, u32), params: B::Params) -> &ImageData {
        match &self.image {
            Some(image) if (image.width, image.height) == size => {
                B::update(image, params);
            }
            _ => {
                self.release();
                self.image = Some(B::create(params, size.0, size.1));
            }
        }
        self.image.as_ref().expect("placeholder created")
    }

    pub(super) fn paint_filled(
        &mut self,
        width: u32,
        height: u32,
        scale: f64,
        params: B::Params,
    ) -> anyrender::Scene {
        let mut scene = anyrender::Scene::new();
        let size = Self::pixel_size(width, height, scale);
        let image = self.ensure(size, params).clone();
        let brush = peniko::ImageBrush::new(image).with_quality(ImageQuality::Medium);
        scene.draw_image(
            brush.as_ref(),
            kurbo::Affine::scale_non_uniform(
                f64::from(width) / f64::from(size.0),
                f64::from(height) / f64::from(size.1),
            ),
        );
        scene
    }
}

pub(super) struct BannerBacking;

impl PlaceholderBacking for BannerBacking {
    type Params = Banner;

    fn create(banner: Self::Params, width: u32, height: u32) -> ImageData {
        BannerImages::placeholder(banner, width, height)
    }

    fn release(image: &ImageData) {
        BannerImages::release(image);
    }
}

pub(crate) struct FittedBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub scale_x: f64,
    pub scale_y: f64,
}

impl FittedBox {
    pub(crate) fn compute(
        container: (f64, f64),
        source: (f64, f64),
        fit: ObjectFit,
        position: &Position,
    ) -> Self {
        let (container_width, container_height) = container;
        let (source_width, source_height) = source;
        let contain = (container_width / source_width).min(container_height / source_height);
        let (scale_x, scale_y) = match fit {
            ObjectFit::Fill => (
                container_width / source_width,
                container_height / source_height,
            ),
            ObjectFit::Contain => (contain, contain),
            ObjectFit::Cover => {
                let cover = (container_width / source_width).max(container_height / source_height);
                (cover, cover)
            }
            ObjectFit::None => (1.0, 1.0),
            ObjectFit::ScaleDown => (contain.min(1.0), contain.min(1.0)),
        };
        let width = source_width * scale_x;
        let height = source_height * scale_y;
        let x = f64::from(
            position
                .horizontal
                .resolve(CSSPixelLength::new((container_width - width) as f32))
                .px(),
        );
        let y = f64::from(
            position
                .vertical
                .resolve(CSSPixelLength::new((container_height - height) as f32))
                .px(),
        );
        Self {
            x,
            y,
            width,
            height,
            scale_x,
            scale_y,
        }
    }

    pub(crate) fn affine(&self) -> kurbo::Affine {
        kurbo::Affine::translate((self.x, self.y))
            .pre_scale_non_uniform(self.scale_x, self.scale_y)
    }
}
