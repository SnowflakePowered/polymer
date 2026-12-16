use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSView};
use objc2_foundation::{NSString, NSURL, NSURLRequest};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::error::Error;
use winit::{dpi::PhysicalSize, window::Window};

pub(super) struct InspectorWebView {
    view: Retained<WKWebView>,
}

impl InspectorWebView {
    pub(super) fn open(window: &Window, frontend: String) -> Result<Self, Box<dyn Error>> {
        let main = MainThreadMarker::new().ok_or("inspector requires the AppKit thread")?;
        let RawWindowHandle::AppKit(handle) = window.window_handle()?.as_raw() else {
            return Err("inspector requires an AppKit window".into());
        };
        let parent = unsafe { &*handle.ns_view.as_ptr().cast::<NSView>() };
        let configuration = unsafe { WKWebViewConfiguration::new(main) };
        let view = unsafe {
            WKWebView::initWithFrame_configuration(main.alloc(), parent.bounds(), &configuration)
        };
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        parent.addSubview(&view);
        let url = NSURL::URLWithString(&NSString::from_str(&frontend))
            .ok_or("invalid inspector URL")?;
        unsafe {
            view.loadRequest(&NSURLRequest::requestWithURL(&url));
        }
        Ok(Self { view })
    }

    pub(super) fn resize(&self, _size: PhysicalSize<u32>) {}
}

impl Drop for InspectorWebView {
    fn drop(&mut self) {
        self.view.removeFromSuperview();
    }
}
