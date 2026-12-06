//! WebView2 login window: InPrivate, with top-level navigation limited to the credential's
//! origins.

use super::{
    LoginRequest,
    session::{PendingFetches, WindowSession},
};
use crate::{app::UserEvent, window_manager::EventLoopProxy};
use polymer_pluginhost::credentials::{SessionRequest, SessionResponse};
use polymer_runtime::frontend::credentials::{LoginEvent, LoginPage};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde::Deserialize;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    error::Error,
    rc::Rc,
};
use tokio::sync::mpsc::UnboundedSender;
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, CoTaskMemPWSTR,
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC, CreateCoreWebView2Environment, ICoreWebView2,
        ICoreWebView2Controller, ICoreWebView2Environment10,
    },
    NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, WebMessageReceivedEventHandler, take_pwstr,
};
use windows::{
    Win32::Foundation::{E_POINTER, HWND, RECT},
    core::{BOOL, Error as WindowsError, HSTRING, Interface, PWSTR},
};
use winit::{
    dpi::PhysicalSize,
    event::WindowEvent,
    window::{Window, WindowId},
};

const SCRIPT: &str = include_str!("login.js");

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum PageMessage {
    Captured {
        fields: BTreeMap<String, String>,
    },
    Fetched {
        id: u64,
        status: Option<u16>,
        url: Option<String>,
        text: Option<String>,
        error: Option<String>,
    },
}

/// What the webview's callbacks share with the window that owns them.
#[derive(Clone)]
struct PageHost {
    page: Rc<LoginPage>,
    events: UnboundedSender<LoginEvent>,
    pending: PendingFetches,
    controller: Rc<RefCell<Option<ICoreWebView2Controller>>>,
    size: Rc<Cell<PhysicalSize<u32>>>,
}

pub(crate) struct LoginWindowHost {
    window: Window,
    host: PageHost,
}

impl LoginWindowHost {
    pub(crate) fn open(
        window: Window,
        request: LoginRequest,
        proxy: EventLoopProxy<UserEvent>,
    ) -> Result<Self, Box<dyn Error>> {
        let RawWindowHandle::Win32(handle) = window.window_handle()?.as_raw() else {
            return Err("login windows require a Win32 window".into());
        };
        let hwnd = HWND(handle.hwnd.get() as *mut _);
        let (events, receiver) = tokio::sync::mpsc::unbounded_channel();
        let host = PageHost {
            page: Rc::new(request.page),
            events,
            pending: PendingFetches::default(),
            controller: Rc::default(),
            size: Rc::new(Cell::new(window.inner_size())),
        };
        host.clone().create(hwnd)?;
        window.set_visible(true);
        window.focus_window();
        let login = WindowSession::connect(window.id(), proxy, host.pending.clone(), receiver);
        let _ = request.reply.send(Ok(login));
        Ok(Self { window, host })
    }

    pub(crate) fn id(&self) -> WindowId {
        self.window.id()
    }

    /// Whether the window should close.
    pub(crate) fn handle_window_event(&self, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::CloseRequested => return true,
            WindowEvent::Focused(true) => self.host.focus(),
            WindowEvent::Resized(size) => self.host.resize(*size),
            WindowEvent::ScaleFactorChanged { .. } => self.host.resize(self.window.inner_size()),
            _ => {}
        }
        false
    }

    pub(crate) fn fetch(&self, id: u64, request: SessionRequest) {
        let message = serde_json::json!({
            "id": id,
            "url": request.url,
            "method": request.method,
            "headers": request.headers,
            "body": request.body,
        })
        .to_string();
        let posted = self
            .host
            .webview()
            .ok_or_else(|| WindowsError::from(E_POINTER))
            .and_then(|webview| unsafe { webview.PostWebMessageAsJson(&HSTRING::from(message)) });
        if let Err(error) = posted {
            self.host.pending.resolve(id, Err(error.to_string()));
        }
    }
}

impl Drop for LoginWindowHost {
    fn drop(&mut self) {
        self.host.pending.fail_all("the login window closed");
        let _ = self.host.events.send(LoginEvent::Closed);
        if let Some(controller) = self.host.controller.borrow_mut().take() {
            let _ = unsafe { controller.Close() };
        }
    }
}

impl PageHost {
    fn webview(&self) -> Option<ICoreWebView2> {
        let controller = self.controller.borrow();
        unsafe { controller.as_ref()?.CoreWebView2().ok() }
    }

    fn focus(&self) {
        if let Some(controller) = self.controller.borrow().as_ref() {
            let _ = unsafe { controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
        }
    }

    fn resize(&self, size: PhysicalSize<u32>) {
        self.size.set(size);
        if let Some(controller) = self.controller.borrow().as_ref() {
            let _ = unsafe { controller.SetBounds(Self::bounds(size)) };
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

    fn allows(&self, uri: &str) -> bool {
        url::Url::parse(uri).is_ok_and(|url| {
            let origin = url.origin().ascii_serialization();
            self.page.origins.contains(&origin)
        })
    }

    fn create(self, hwnd: HWND) -> windows::core::Result<()> {
        let environment_handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
            move |result, environment| {
                result?;
                let environment = environment
                    .ok_or_else(|| WindowsError::from(E_POINTER))?
                    .cast::<ICoreWebView2Environment10>()?;
                let host = self.clone();
                let controller_handler = CreateCoreWebView2ControllerCompletedHandler::create(
                    Box::new(move |result, controller| {
                        result?;
                        host.attach(controller.ok_or_else(|| WindowsError::from(E_POINTER))?)
                    }),
                );
                unsafe {
                    let options = environment.CreateCoreWebView2ControllerOptions()?;
                    options.SetIsInPrivateModeEnabled(true)?;
                    environment.CreateCoreWebView2ControllerWithOptions(
                        hwnd,
                        &options,
                        &controller_handler,
                    )
                }
            },
        ));
        unsafe { CreateCoreWebView2Environment(&environment_handler) }
    }

    fn attach(self, controller: ICoreWebView2Controller) -> windows::core::Result<()> {
        unsafe {
            controller.SetBounds(Self::bounds(self.size.get()))?;
            controller.SetIsVisible(true)?;
            let _ = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
            let webview = controller.CoreWebView2()?;
            *self.controller.borrow_mut() = Some(controller);
            self.observe(&webview)?;
            let config = serde_json::json!({
                "origins": self.page.origins,
                "fields": self.page.fields,
                "stylesheet": self.page.stylesheet,
            });
            let script = SCRIPT.replace("__POLYMER_LOGIN__", &config.to_string());
            let login = self.page.login.clone();
            let navigator = webview.clone();
            let added = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                move |result, _| {
                    result?;
                    let uri = CoTaskMemPWSTR::from(login.as_str());
                    navigator.Navigate(*uri.as_ref().as_pcwstr())
                },
            ));
            webview.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(script), &added)
        }
    }

    fn observe(&self, webview: &ICoreWebView2) -> windows::core::Result<()> {
        let mut token = 0;
        let host = self.clone();
        let starting = NavigationStartingEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut uri = PWSTR::null();
            unsafe { args.Uri(&mut uri)? };
            let allowed = host.allows(&take_pwstr(uri));
            if allowed {
                host.pending.fail_all("the login page navigated away");
            }
            unsafe { args.SetCancel(!allowed) }
        }));
        let host = self.clone();
        let completed = NavigationCompletedEventHandler::create(Box::new(move |webview, args| {
            let (Some(webview), Some(args)) = (webview, args) else {
                return Ok(());
            };
            let mut success = BOOL::default();
            let mut source = PWSTR::null();
            unsafe {
                args.IsSuccess(&mut success)?;
                webview.Source(&mut source)?;
            }
            if success.as_bool() && host.allows(&take_pwstr(source)) {
                let _ = host.events.send(LoginEvent::Loaded);
            }
            Ok(())
        }));
        let blocked = NewWindowRequestedEventHandler::create(Box::new(|_, args| match args {
            Some(args) => unsafe { args.SetHandled(true) },
            None => Ok(()),
        }));
        let host = self.clone();
        let received = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut source = PWSTR::null();
            let mut message = PWSTR::null();
            unsafe {
                args.Source(&mut source)?;
                if !host.allows(&take_pwstr(source)) {
                    return Ok(());
                }
                args.TryGetWebMessageAsString(&mut message)?;
            }
            if let Ok(message) = serde_json::from_str(&take_pwstr(message)) {
                host.receive(message);
            }
            Ok(())
        }));
        unsafe {
            webview.add_NavigationStarting(&starting, &mut token)?;
            webview.add_NavigationCompleted(&completed, &mut token)?;
            webview.add_NewWindowRequested(&blocked, &mut token)?;
            webview.add_WebMessageReceived(&received, &mut token)
        }
    }

    fn receive(&self, message: PageMessage) {
        match message {
            PageMessage::Captured { fields } => {
                let _ = self.events.send(LoginEvent::Captured(fields));
            }
            PageMessage::Fetched {
                id,
                status: Some(status),
                url: Some(url),
                text: Some(text),
                error: None,
            } => self
                .pending
                .resolve(id, Ok(SessionResponse { status, url, text })),
            PageMessage::Fetched { id, error, .. } => self.pending.resolve(
                id,
                Err(error.unwrap_or_else(|| "the in-page fetch failed".to_owned())),
            ),
        }
    }
}
