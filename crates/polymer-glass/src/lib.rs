#[cfg(feature = "render")]
mod render;

use dashmap::DashMap;
use peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};
use std::sync::{Arc, LazyLock};

#[cfg(feature = "render")]
pub use render::{GlassBackdrop, GlassTextures};

static IMAGES: LazyLock<DashMap<u64, GlassParams>> = LazyLock::new(DashMap::new);

/// The look of one glass surface, in its placeholder's pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlassParams {
    /// Corner radii: top left, top right, bottom right, bottom left.
    pub radii: [f32; 4],
    pub bend: f32,
    pub dispersion: f32,
    pub tint: f32,
    pub rim: f32,
    /// Blur radius of the backdrop, in pixels.
    pub frost: f32,
    pub saturation: f32,
    pub brightness: f32,
    /// Luminance the tint mixes towards.
    pub tone: f32,
    /// Width of the refracting band along the edge, in pixels.
    pub lens: f32,
    /// Whether the glass refracts the shell beneath it. Without it the body
    /// is see-through, for glass over a native backdrop blur.
    pub refracts: bool,
    pub clear: bool,
    pub tint_color: Option<[f32; 4]>,
}

impl GlassParams {
    /// How far outside its bounds the glass samples its backdrop.
    pub fn margin(&self) -> f32 {
        (self.frost + self.lens * self.bend * (1.0 + self.dispersion * 0.35)).ceil() + 1.0
    }
}

/// Transparent placeholder images that the shell rasterizer replaces with
/// glass refracting the chrome painted beneath them.
pub struct GlassImages;

impl GlassImages {
    pub fn placeholder(params: GlassParams, width: u32, height: u32) -> ImageData {
        let image = ImageData {
            data: Blob::new(Arc::new(vec![0; width as usize * height as usize * 4])),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::AlphaPremultiplied,
            width,
            height,
        };
        IMAGES.insert(image.data.id(), params);
        image
    }

    pub fn update(image: &ImageData, params: GlassParams) {
        IMAGES.insert(image.data.id(), params);
    }

    pub fn release(image: &ImageData) {
        IMAGES.remove(&image.data.id());
    }

    pub fn params(image: &ImageData) -> Option<GlassParams> {
        IMAGES.get(&image.data.id()).map(|params| *params)
    }
}
