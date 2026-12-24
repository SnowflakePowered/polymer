use std::sync::{Arc, OnceLock};

/// An image decoded in the background, drawn once it is ready.
pub struct OverlayIcon {
    image: Arc<OnceLock<Option<egui::ColorImage>>>,
    texture: OnceLock<egui::TextureHandle>,
}

impl OverlayIcon {
    const POLL: std::time::Duration = std::time::Duration::from_millis(50);

    pub fn load(decode: impl FnOnce() -> Option<egui::ColorImage> + Send + 'static) -> Self {
        let image = Arc::new(OnceLock::new());
        let decoded = image.clone();
        std::thread::spawn(move || decoded.set(decode()));
        Self {
            image,
            texture: OnceLock::new(),
        }
    }

    /// Whether the icon was drawn, rather than still loading or unreadable.
    pub fn paint(&self, ui: &egui::Ui, rect: egui::Rect) -> bool {
        let Some(image) = self.image.get() else {
            ui.ctx().request_repaint_after(Self::POLL);
            return false;
        };
        let Some(image) = image else {
            return false;
        };
        let texture = self.texture.get_or_init(|| {
            ui.ctx()
                .load_texture("icon", image.clone(), egui::TextureOptions::LINEAR)
        });
        egui::Image::new(texture)
            .rounding(rect.height() * 0.2)
            .paint_at(ui, rect);
        true
    }
}
