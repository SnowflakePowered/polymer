use block2::DynBlock;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel},
};
use objc2_web_kit::{
    WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKWebView,
};
use std::error::Error;
use wry::{WebView, WebViewExtMacOS};

pub(super) struct Forwarded {
    inner: Retained<ProtocolObject<dyn WKNavigationDelegate>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "PolymerLoginNavigationDelegate"]
    #[ivars = Forwarded]
    pub(super) struct MainFrameNavigation;

    unsafe impl NSObjectProtocol for MainFrameNavigation {}

    unsafe impl WKNavigationDelegate for MainFrameNavigation {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_policy(
            &self,
            webview: &WKWebView,
            action: &WKNavigationAction,
            handler: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            let subframe = unsafe { action.targetFrame() }
                .is_some_and(|frame| !unsafe { frame.isMainFrame() });
            if subframe {
                handler.call((WKNavigationActionPolicy::Allow,));
                return;
            }
            unsafe {
                self.ivars()
                    .inner
                    .webView_decidePolicyForNavigationAction_decisionHandler(webview, action, handler)
            }
        }
    }

    impl MainFrameNavigation {
        #[unsafe(method(respondsToSelector:))]
        fn responds_to_selector(&self, selector: Sel) -> bool {
            let own: bool = unsafe { msg_send![super(self), respondsToSelector: selector] };
            own || self.ivars().inner.respondsToSelector(selector)
        }

        #[unsafe(method(forwardingTargetForSelector:))]
        fn forwarding_target(&self, _selector: Sel) -> *mut AnyObject {
            Retained::as_ptr(&self.ivars().inner).cast_mut().cast()
        }
    }
);

impl MainFrameNavigation {
    pub(super) fn install(webview: &WebView) -> Result<Retained<Self>, Box<dyn Error>> {
        let main = MainThreadMarker::new().ok_or("login windows require the AppKit thread")?;
        let view = webview.webview();
        let inner = unsafe { view.navigationDelegate() }.ok_or("wry set no navigation delegate")?;
        let this = Self::alloc(main).set_ivars(Forwarded { inner });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        unsafe { view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*this))) };
        Ok(this)
    }
}
