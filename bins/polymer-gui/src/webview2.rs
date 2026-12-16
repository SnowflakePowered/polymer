use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    error::Error,
    rc::Rc,
};
use webview2_com::{
    CoTaskMemPWSTR, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC, CreateCoreWebView2Environment, ICoreWebView2,
        ICoreWebView2Controller, ICoreWebView2Environment10,
    },
};
use windows::{
    Win32::Foundation::{E_POINTER, HWND, RECT},
    core::{Error as WindowsError, HRESULT, Interface},
};
use winit::{dpi::PhysicalSize, window::Window};

#[derive(Clone)]
pub(crate) struct WebView2Host {
    controller: Rc<RefCell<Option<ICoreWebView2Controller>>>,
    size: Rc<Cell<PhysicalSize<u32>>>,
}

impl WebView2Host {
    pub(crate) fn window_hwnd(window: &Window) -> Result<HWND, Box<dyn Error>> {
        match window.window_handle()?.as_raw() {
            RawWindowHandle::Win32(handle) => Ok(HWND(handle.hwnd.get() as *mut _)),
            _ => Err("WebView2 requires a Win32 window".into()),
        }
    }

    pub(crate) fn create(
        window: &Window,
        in_private: bool,
        focus_on_attach: bool,
        on_ready: impl FnOnce(ICoreWebView2) -> windows::core::Result<()> + 'static,
    ) -> Result<Self, Box<dyn Error>> {
        let hwnd = Self::window_hwnd(window)?;
        let host = Self {
            controller: Rc::default(),
            size: Rc::new(Cell::new(window.inner_size())),
        };
        let attached_host = host.clone();
        let mut on_ready = Some(on_ready);
        let environment_handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
            move |result, environment| {
                result?;
                let environment = environment.ok_or_else(|| WindowsError::from(E_POINTER))?;
                let slot = attached_host.clone();
                let ready = on_ready.take();
                let controller_handler = CreateCoreWebView2ControllerCompletedHandler::create(
                    Box::new(move |result, controller| {
                        result?;
                        let controller = controller.ok_or_else(|| WindowsError::from(E_POINTER))?;
                        unsafe {
                            controller.SetBounds(Self::bounds(slot.size.get()))?;
                            controller.SetIsVisible(true)?;
                            if focus_on_attach {
                                let _ = controller
                                    .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                            }
                            let webview = controller.CoreWebView2()?;
                            *slot.controller.borrow_mut() = Some(controller);
                            if let Some(ready) = ready {
                                ready(webview)?;
                            }
                        }
                        Ok(())
                    }),
                );
                unsafe {
                    if in_private {
                        let environment = environment.cast::<ICoreWebView2Environment10>()?;
                        let options = environment.CreateCoreWebView2ControllerOptions()?;
                        options.SetIsInPrivateModeEnabled(true)?;
                        environment.CreateCoreWebView2ControllerWithOptions(
                            hwnd,
                            &options,
                            &controller_handler,
                        )
                    } else {
                        environment.CreateCoreWebView2Controller(hwnd, &controller_handler)
                    }
                }
            },
        ));
        unsafe { CreateCoreWebView2Environment(&environment_handler) }
            .map_err(|error| WindowsError::from(HRESULT(error.code().0)))?;
        Ok(host)
    }

    pub(crate) fn navigate(webview: &ICoreWebView2, url: &str) -> windows::core::Result<()> {
        let uri = CoTaskMemPWSTR::from(url);
        unsafe { webview.Navigate(*uri.as_ref().as_pcwstr()) }
    }

    pub(crate) fn webview(&self) -> Option<ICoreWebView2> {
        let controller = self.controller.borrow();
        unsafe { controller.as_ref()?.CoreWebView2().ok() }
    }

    pub(crate) fn focus(&self) {
        if let Some(controller) = self.controller.borrow().as_ref() {
            let _ = unsafe { controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
        }
    }

    pub(crate) fn resize(&self, size: PhysicalSize<u32>) {
        self.size.set(size);
        if let Some(controller) = self.controller.borrow().as_ref() {
            let _ = unsafe { controller.SetBounds(Self::bounds(size)) };
        }
    }

    pub(crate) fn close(&self) {
        if let Some(controller) = self.controller.borrow_mut().take() {
            let _ = unsafe { controller.Close() };
        }
    }

    const fn bounds(size: PhysicalSize<u32>) -> RECT {
        RECT {
            left: 0,
            top: 0,
            right: size.width as i32,
            bottom: size.height as i32,
        }
    }
}
