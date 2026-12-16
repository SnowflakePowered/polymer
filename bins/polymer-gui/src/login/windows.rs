use super::{
    LoginRequest,
    session::{PendingFetches, WindowSession},
};
use crate::{app::UserEvent, webview2::WebView2Host, window_manager::EventLoopProxy};
use polymer_pluginhost::credentials::{SessionRequest, SessionResponse};
use polymer_runtime::frontend::credentials::{LoginEvent, LoginPage};
use serde::Deserialize;
use std::{collections::BTreeMap, error::Error, rc::Rc};
use tokio::sync::mpsc::UnboundedSender;
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    Microsoft::Web::WebView2::Win32::ICoreWebView2, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler, WebMessageReceivedEventHandler,
    take_pwstr,
};
use windows::{
    Win32::Foundation::E_POINTER,
    core::{BOOL, Error as WindowsError, HSTRING, PWSTR},
};
use winit::{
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

#[derive(Clone)]
struct PageHost {
    page: Rc<LoginPage>,
    events: UnboundedSender<LoginEvent>,
    pending: PendingFetches,
}

pub(crate) struct LoginWindowHost {
    window: Window,
    webview: WebView2Host,
    host: PageHost,
}

impl LoginWindowHost {
    pub(crate) fn open(
        window: Window,
        request: LoginRequest,
        proxy: EventLoopProxy<UserEvent>,
    ) -> Result<Self, Box<dyn Error>> {
        let (events, receiver) = tokio::sync::mpsc::unbounded_channel();
        let host = PageHost {
            page: Rc::new(request.page),
            events,
            pending: PendingFetches::default(),
        };
        let attached = host.clone();
        let webview =
            WebView2Host::create(&window, true, true, move |webview| attached.attach(webview))?;
        window.set_visible(true);
        window.focus_window();
        let login = WindowSession::connect(window.id(), proxy, host.pending.clone(), receiver);
        let _ = request.reply.send(Ok(login));
        Ok(Self {
            window,
            webview,
            host,
        })
    }

    pub(crate) fn id(&self) -> WindowId {
        self.window.id()
    }

    pub(crate) fn handle_window_event(&self, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::CloseRequested => return true,
            WindowEvent::Focused(true) => self.webview.focus(),
            WindowEvent::Resized(size) => self.webview.resize(*size),
            WindowEvent::ScaleFactorChanged { .. } => self.webview.resize(self.window.inner_size()),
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
            .webview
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
        self.webview.close();
    }
}

impl PageHost {
    fn allows(&self, uri: &str) -> bool {
        url::Url::parse(uri).is_ok_and(|url| {
            let origin = url.origin().ascii_serialization();
            self.page.origins.contains(&origin)
        })
    }

    fn attach(self, webview: ICoreWebView2) -> windows::core::Result<()> {
        unsafe {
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
                    WebView2Host::navigate(&navigator, &login)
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
