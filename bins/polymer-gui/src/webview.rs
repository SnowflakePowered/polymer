use std::{error::Error, ops::Deref};
use winit::dpi::PhysicalSize;
#[cfg(target_os = "linux")]
use winit::window::Window;
#[cfg(not(target_os = "linux"))]
use wry::raw_window_handle::HasWindowHandle;
use wry::{WebView, WebViewBuilder};

#[cfg(target_os = "linux")]
thread_local! {
    static LIVE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) struct HostedWebView(WebView);

impl HostedWebView {
    #[cfg(target_os = "linux")]
    pub(crate) const PUMP_INTERVAL: std::time::Duration = std::time::Duration::from_millis(8);

    #[cfg(not(target_os = "linux"))]
    pub(crate) fn open(
        builder: WebViewBuilder,
        window: &impl HasWindowHandle,
    ) -> Result<Self, Box<dyn Error>> {
        Ok(Self(builder.build(window)?))
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn open(builder: WebViewBuilder, window: &Window) -> Result<Self, Box<dyn Error>> {
        if !gtk::is_initialized_main_thread() {
            return Err("webviews need GTK on an X11 display".into());
        }
        let webview = builder
            .with_bounds(Self::bounds(window.inner_size()))
            .build_as_child(window)
            .map_err(|error| format!("webviews need an X11 window: {error}"))?;
        LIVE.set(LIVE.get() + 1);
        Ok(Self(webview))
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn init() {
        gtk::gdk::set_allowed_backends("x11");
        if let Err(error) = gtk::init() {
            tracing::warn!(%error, "polymer: GTK is unavailable, so webview windows are disabled");
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn pump() -> bool {
        if gtk::is_initialized_main_thread() {
            while gtk::events_pending() {
                gtk::main_iteration_do(false);
            }
        }
        LIVE.get() > 0
    }

    #[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
    pub(crate) fn resize(&self, size: PhysicalSize<u32>) {
        #[cfg(target_os = "linux")]
        let _ = self.0.set_bounds(Self::bounds(size));
    }

    #[cfg(target_os = "linux")]
    fn bounds(size: PhysicalSize<u32>) -> wry::Rect {
        wry::Rect {
            position: winit::dpi::PhysicalPosition::new(0, 0).into(),
            size: size.into(),
        }
    }
}

#[cfg(target_os = "linux")]
impl Drop for HostedWebView {
    fn drop(&mut self) {
        LIVE.set(LIVE.get().saturating_sub(1));
    }
}

impl Deref for HostedWebView {
    type Target = WebView;

    fn deref(&self) -> &WebView {
        &self.0
    }
}
