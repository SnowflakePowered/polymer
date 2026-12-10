use super::image::ImageLoader;
use anyrender::PaintScene as _;
use blitz_dom::IntrinsicSizes;
use blitz_dom::node::{ComputedStyles, Widget};
use dashmap::DashMap;
use peniko::{ImageData, ImageQuality};
use polymer_banner::model::{ModelCamera, ModelImage, ModelScene, ModelView};
use polymer_banner::{Banner, BannerImages};
use std::sync::{Arc, OnceLock, Weak};

/// Fetches and parses each model `src` once for every `<model-viewer>` that
/// shows it, and the images those elements place on labels.
pub(super) struct ModelLoader {
    images: Arc<ImageLoader>,
    scenes: DashMap<String, Weak<OnceLock<ModelScene>>>,
}

impl ModelLoader {
    pub(super) fn new(images: Arc<ImageLoader>) -> Self {
        Self {
            images,
            scenes: DashMap::new(),
        }
    }

    fn scene(&self, source: &str) -> Arc<OnceLock<ModelScene>> {
        if let Some(scene) = self.scenes.get(source).and_then(|scene| scene.upgrade()) {
            return scene;
        }
        let scene = Arc::new(OnceLock::new());
        self.scenes
            .insert(source.to_owned(), Arc::downgrade(&scene));
        let pending = Arc::downgrade(&scene);
        self.images.request(source, move |bytes| {
            if let Some(scene) = pending.upgrade()
                && let Some(parsed) = ModelScene::parse(&bytes)
            {
                scene.set(parsed).ok();
            }
        });
        scene
    }
}

/// Owns a `<model-viewer>`, whose glTF binary `src` the shell rasterizer
/// draws in place of a placeholder image, following model-viewer's
/// `camera-orbit`, `field-of-view`, `orientation`, `auto-rotate` and
/// `rotation-per-second`.
/// `label-src` replaces the base color of the material named `label-material`;
/// `label-fit="disc"` spreads it across a whole disc face instead of the label ring.
pub(super) struct ModelViewerWidget {
    loader: Arc<ModelLoader>,
    view: Arc<ModelView>,
    camera: ModelCamera,
    rotate: bool,
    rate: f32,
    placeholder: Option<ImageData>,
}

impl ModelViewerWidget {
    pub(super) const TAG: &str = "model-viewer";
    const DEFAULT_RATE: f32 = 32.0;

    pub(super) fn new(loader: Arc<ModelLoader>) -> Self {
        Self {
            loader,
            view: Arc::default(),
            camera: ModelCamera::default(),
            rotate: false,
            rate: Self::DEFAULT_RATE.to_radians(),
            placeholder: None,
        }
    }

    fn angle(token: &str) -> Option<f32> {
        if let Some(degrees) = token.strip_suffix("deg") {
            return degrees.parse::<f32>().ok().map(f32::to_radians);
        }
        token.strip_suffix("rad").unwrap_or(token).parse().ok()
    }

    fn load(&mut self, source: Option<&str>) {
        self.release();
        self.view = Arc::new(ModelView {
            scene: source.map_or_else(Arc::default, |source| self.loader.scene(source)),
            label: self.view.label.clone(),
            ..ModelView::default()
        });
        self.publish_camera();
    }

    fn load_label(&self, source: Option<&str>) {
        let label = self.view.label.clone();
        {
            let mut label = label.lock().expect("model label lock");
            label.source = source.map(str::to_owned);
            label.image = None;
            label.revision += 1;
        }
        let Some(source) = source else {
            return;
        };
        let requested = source.to_owned();
        self.loader.images.request(source, move |bytes| {
            let image = ModelImage::decode(&bytes, ModelImage::LABEL_DIMENSION).map(Arc::new);
            let mut label = label.lock().expect("model label lock");
            if label.source.as_deref() != Some(requested.as_str()) {
                return;
            }
            label.image = image;
            label.revision += 1;
        });
    }

    fn publish_camera(&self) {
        let mut camera = self.camera;
        camera.spin = if self.rotate { self.rate } else { 0.0 };
        *self.view.camera.lock().expect("model camera lock") = camera;
        self.view.touch();
    }

    fn release(&mut self) {
        if let Some(image) = self.placeholder.take() {
            BannerImages::release(&image);
        }
    }
}

impl Drop for ModelViewerWidget {
    fn drop(&mut self) {
        self.release();
    }
}

impl Widget for ModelViewerWidget {
    fn attribute_changed(&mut self, name: &str, _old_value: Option<&str>, new_value: Option<&str>) {
        match name {
            "src" => self.load(new_value),
            "label-src" => self.load_label(new_value),
            "label-fit" => {
                let mut label = self.view.label.lock().expect("model label lock");
                label.disc = new_value == Some("disc");
                label.revision += 1;
            }
            "label-material" => {
                let mut label = self.view.label.lock().expect("model label lock");
                label.material = new_value.unwrap_or_default().to_owned();
                label.revision += 1;
            }
            "camera-orbit" => {
                let defaults = ModelCamera::default();
                let mut tokens = new_value.unwrap_or_default().split_whitespace();
                self.camera.theta = tokens
                    .next()
                    .and_then(Self::angle)
                    .unwrap_or(defaults.theta);
                self.camera.phi = tokens.next().and_then(Self::angle).unwrap_or(defaults.phi);
                self.camera.distance = tokens
                    .next()
                    .and_then(|token| token.strip_suffix('%'))
                    .and_then(|percent| percent.parse::<f32>().ok())
                    .map_or(defaults.distance, |percent| percent / 100.0);
            }
            "field-of-view" => {
                self.camera.fov = new_value
                    .and_then(Self::angle)
                    .unwrap_or(ModelCamera::default().fov);
            }
            "orientation" => {
                let mut tokens = new_value.unwrap_or_default().split_whitespace();
                self.camera.orientation =
                    std::array::from_fn(|_| tokens.next().and_then(Self::angle).unwrap_or(0.0));
            }
            "auto-rotate" => self.rotate = new_value.is_some(),
            "rotation-per-second" => {
                self.rate = new_value
                    .and_then(Self::angle)
                    .unwrap_or(Self::DEFAULT_RATE.to_radians());
            }
            _ => return,
        }
        self.publish_camera();
    }

    fn requires_redraw(&self) -> bool {
        self.rotate && self.placeholder.is_some()
    }

    fn intrinsic_sizes(&self) -> IntrinsicSizes {
        IntrinsicSizes {
            width: Some(300.0),
            height: Some(150.0),
            ratio: None,
        }
    }

    fn paint(
        &mut self,
        _render_ctx: &mut dyn anyrender::RenderContext,
        _styles: &ComputedStyles,
        width: u32,
        height: u32,
        scale: f64,
    ) -> anyrender::Scene {
        let mut scene = anyrender::Scene::new();
        if self.view.scene.get().is_none() {
            return scene;
        }
        let pixels = |length: u32| ((f64::from(length) * scale).ceil() as u32).max(1);
        let size = (pixels(width), pixels(height));
        if self
            .placeholder
            .as_ref()
            .is_none_or(|image| (image.width, image.height) != size)
        {
            self.release();
            self.placeholder = Some(BannerImages::placeholder(
                Banner::Model(self.view.clone()),
                size.0,
                size.1,
            ));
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
