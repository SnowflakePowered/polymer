use crate::webview::HostedWebView;
use std::error::Error;
use winit::{dpi::PhysicalSize, window::Window};
use wry::WebViewBuilder;

pub(super) struct InspectorWebView(HostedWebView);

impl InspectorWebView {
    pub(super) fn open(window: &Window, frontend: String) -> Result<Self, Box<dyn Error>> {
        let builder = WebViewBuilder::new().with_url(frontend);
        Ok(Self(HostedWebView::open(builder, window)?))
    }

    pub(super) fn resize(&self, size: PhysicalSize<u32>) {
        self.0.resize(size);
    }
}
