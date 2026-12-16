use crate::webview2::WebView2Host;
use std::error::Error;
use winit::{dpi::PhysicalSize, window::Window};

pub(super) struct InspectorWebView {
    host: WebView2Host,
}

impl InspectorWebView {
    pub(super) fn open(window: &Window, frontend: String) -> Result<Self, Box<dyn Error>> {
        let host = WebView2Host::create(window, false, false, move |webview| {
            WebView2Host::navigate(&webview, &frontend)
        })?;
        Ok(Self { host })
    }

    pub(super) fn resize(&self, size: PhysicalSize<u32>) {
        self.host.resize(size);
    }
}

impl Drop for InspectorWebView {
    fn drop(&mut self) {
        self.host.close();
    }
}
