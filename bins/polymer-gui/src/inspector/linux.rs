use std::error::Error;
use winit::window::Window;

pub(super) struct InspectorWebView;

impl InspectorWebView {
    pub(super) fn open(_window: &Window, _frontend: String) -> Result<Self, Box<dyn Error>> {
        Err("the inspector window is not supported on Linux".into())
    }
}
