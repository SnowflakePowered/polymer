use std::error::Error;
use winit::window::Window;
use wry::{WebView, WebViewBuilder};

pub(super) struct InspectorWebView {
    _webview: WebView,
}

impl InspectorWebView {
    pub(super) fn open(window: &Window, frontend: String) -> Result<Self, Box<dyn Error>> {
        let webview = WebViewBuilder::new().with_url(frontend).build(window)?;
        Ok(Self { _webview: webview })
    }
}
