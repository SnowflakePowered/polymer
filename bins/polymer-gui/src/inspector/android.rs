use std::error::Error;
use winit::{dpi::PhysicalSize, window::Window};

pub(super) struct InspectorWebView;

impl InspectorWebView {
    pub(super) fn open(_window: &Window, _frontend: String) -> Result<Self, Box<dyn Error>> {
        Err("the inspector is not available on Android".into())
    }

    pub(super) fn resize(&self, _size: PhysicalSize<u32>) {}
}
