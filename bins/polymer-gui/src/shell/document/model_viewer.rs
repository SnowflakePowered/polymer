use super::image::ImageLoader;
use super::placeholder::{BannerBacking, WidgetPlaceholder};
use blitz_dom::IntrinsicSizes;
use blitz_dom::node::{ComputedStyles, Widget};
use blitz_traits::net::Bytes;
use dashmap::DashMap;
use polymer_banner::Banner;
use polymer_banner::model::{
    ModelBinding, ModelBindings, ModelCamera, ModelImage, ModelScene, ModelView,
};
use std::sync::Mutex;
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
/// `data-<material>-<property>` binds the glTF material `<material>`:
/// `src` replaces its base color image, `shader` appends a WGSL `finish`
/// function that shades it, and `color` and `params` reach that function as
/// `material.color` and `material.params`.
pub(super) struct ModelViewerWidget {
    loader: Arc<ModelLoader>,
    view: Arc<ModelView>,
    camera: ModelCamera,
    rotate: bool,
    rate: f32,
    placeholder: WidgetPlaceholder<BannerBacking>,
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
            placeholder: WidgetPlaceholder::default(),
        }
    }

    fn angle(token: &str) -> Option<f32> {
        if let Some(degrees) = token.strip_suffix("deg") {
            return degrees.parse::<f32>().ok().map(f32::to_radians);
        }
        token.strip_suffix("rad").unwrap_or(token).parse().ok()
    }

    fn load(&mut self, source: Option<&str>) {
        self.placeholder.release();
        self.view = Arc::new(ModelView {
            scene: source.map_or_else(Arc::default, |source| self.loader.scene(source)),
            bindings: self.view.bindings.clone(),
            ..ModelView::default()
        });
        self.publish_camera();
    }

    fn bind(&self, name: &str, value: Option<&str>) -> bool {
        let Some((material, property)) = name
            .strip_prefix("data-")
            .and_then(|binding| binding.rsplit_once('-'))
        else {
            return false;
        };
        let bindings = self.view.bindings.clone();
        let mut state = bindings.lock().expect("model bindings lock");
        let binding = state.materials.entry(material.to_owned()).or_default();
        match property {
            "src" => {
                binding.source = value.map(str::to_owned);
                binding.image = None;
                if let Some(source) = value {
                    let bindings = bindings.clone();
                    Self::fetch(
                        &self.loader,
                        source,
                        material,
                        move |binding, bytes| {
                            binding.image = ModelImage::decode(&bytes, ModelImage::LABEL_DIMENSION)
                                .map(Arc::new);
                        },
                        bindings,
                        |binding| binding.source.as_deref(),
                    );
                }
            }
            "shader" => {
                binding.shader_source = value.map(str::to_owned);
                binding.shader = None;
                if let Some(source) = value {
                    let bindings = bindings.clone();
                    Self::fetch(
                        &self.loader,
                        source,
                        material,
                        move |binding, bytes| {
                            binding.shader = std::str::from_utf8(&bytes).ok().map(Arc::from);
                        },
                        bindings,
                        |binding| binding.shader_source.as_deref(),
                    );
                }
            }
            "color" => binding.color = value.and_then(Self::color),
            "params" => {
                let mut tokens = value.unwrap_or_default().split_whitespace();
                binding.params = std::array::from_fn(|_| {
                    tokens
                        .next()
                        .and_then(|token| token.parse().ok())
                        .unwrap_or(0.0)
                });
            }
            _ => return false,
        }
        state.revision += 1;
        true
    }

    /// Fetches `source` and stores what `apply` makes of it, unless the
    /// binding moved on to another source meanwhile.
    fn fetch(
        loader: &ModelLoader,
        source: &str,
        material: &str,
        apply: impl FnOnce(&mut ModelBinding, Bytes) + Send + Sync + 'static,
        bindings: Arc<Mutex<ModelBindings>>,
        current: fn(&ModelBinding) -> Option<&str>,
    ) {
        let requested = source.to_owned();
        let material = material.to_owned();
        loader.images.request(source, move |bytes| {
            let mut state = bindings.lock().expect("model bindings lock");
            let Some(binding) = state.materials.get_mut(&material) else {
                return;
            };
            if current(binding) != Some(requested.as_str()) {
                return;
            }
            apply(binding, bytes);
            state.revision += 1;
        });
    }

    /// A `#rgb`, `#rrggbb` or `#rrggbbaa` color, as linear RGB and alpha.
    fn color(value: &str) -> Option<[f32; 4]> {
        let hex = value.trim().strip_prefix('#')?;
        let digits = match hex.len() {
            3 | 4 => hex
                .chars()
                .flat_map(|digit| [digit, digit])
                .collect::<String>(),
            6 | 8 => hex.to_owned(),
            _ => return None,
        };
        let channel = |index: usize| {
            digits
                .get(index * 2..index * 2 + 2)
                .map_or(Some(1.0), |pair| {
                    u8::from_str_radix(pair, 16)
                        .ok()
                        .map(|value| f32::from(value) / 255.0)
                })
        };
        let linear = |value: f32| {
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        Some([
            linear(channel(0)?),
            linear(channel(1)?),
            linear(channel(2)?),
            channel(3)?,
        ])
    }

    fn publish_camera(&self) {
        let mut camera = self.camera;
        camera.spin = if self.rotate { self.rate } else { 0.0 };
        *self.view.camera.lock().expect("model camera lock") = camera;
        self.view.touch();
    }
}

impl Widget for ModelViewerWidget {
    fn attribute_changed(&mut self, name: &str, _old_value: Option<&str>, new_value: Option<&str>) {
        if self.bind(name, new_value) {
            return;
        }
        match name {
            "src" => self.load(new_value),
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
        if self.view.scene.get().is_none() {
            return anyrender::Scene::new();
        }
        self.placeholder
            .paint_filled(width, height, scale, Banner::Model(self.view.clone()))
    }
}
