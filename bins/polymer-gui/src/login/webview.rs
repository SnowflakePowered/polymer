use super::{
    LoginId, LoginRequest, LoginSurface,
    session::{PendingFetches, WindowSession},
};
use crate::{app::UserEvent, webview::HostedWebView, window_manager::EventLoopProxy};
use polymer_pluginhost::credentials::{SessionRequest, SessionResponse};
use polymer_runtime::frontend::credentials::{LoginEvent, LoginPage};
use serde::Deserialize;
use std::{collections::BTreeMap, error::Error, sync::Arc};
use tokio::sync::mpsc::UnboundedSender;
use winit::{event::WindowEvent, window::WindowId};
use wry::{NewWindowResponse, PermissionResponse, WebViewBuilder};

const SCRIPT: &str = include_str!("login.js");

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum PageMessage {
    Loaded,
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

/// What the page's handlers share; on Android they run on the activity's thread.
#[derive(Clone)]
struct PageHost {
    page: Arc<LoginPage>,
    events: UnboundedSender<LoginEvent>,
    pending: PendingFetches,
}

pub(crate) struct LoginWindowHost {
    webview: HostedWebView,
    #[cfg(target_os = "macos")]
    _navigation: objc2::rc::Retained<super::macos::MainFrameNavigation>,
    window: LoginSurface,
    host: PageHost,
}

impl LoginWindowHost {
    pub(crate) fn open(
        window: LoginSurface,
        request: LoginRequest,
        proxy: EventLoopProxy<UserEvent>,
    ) -> Result<Self, Box<dyn Error>> {
        let (events, receiver) = tokio::sync::mpsc::unbounded_channel();
        let host = PageHost {
            page: Arc::new(request.page),
            events,
            pending: PendingFetches::default(),
        };
        let config = serde_json::json!({
            "origins": host.page.origins,
            "fields": host.page.fields,
            "stylesheet": host.page.stylesheet,
        });
        let navigating = host.clone();
        let received = host.clone();
        let builder = WebViewBuilder::new()
            .with_incognito(true)
            .with_download_started_handler(|_, _| false)
            .with_permission_handler(|_| PermissionResponse::Deny)
            .with_initialization_script(SCRIPT.replace("__POLYMER_LOGIN__", &config.to_string()))
            .with_navigation_handler(move |uri| {
                let allowed = navigating.allows(&uri);
                if allowed {
                    navigating.pending.fail_all("the login page navigated away");
                }
                allowed
            })
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_ipc_handler(move |request| {
                if !received.allows(&request.uri().to_string()) {
                    return;
                }
                if let Ok(message) = serde_json::from_str(request.body()) {
                    received.receive(message);
                }
            })
            .with_url(host.page.login.clone());
        let webview = HostedWebView::open(builder, &window)?;
        #[cfg(target_os = "macos")]
        let navigation = super::macos::MainFrameNavigation::install(&webview)?;
        #[cfg(not(target_os = "android"))]
        {
            window.set_visible(true);
            window.focus_window();
        }
        let login = Self {
            webview,
            #[cfg(target_os = "macos")]
            _navigation: navigation,
            window,
            host,
        };
        let session =
            WindowSession::connect(login.id(), proxy, login.host.pending.clone(), receiver);
        let _ = request.reply.send(Ok(session));
        Ok(login)
    }

    pub(crate) fn id(&self) -> LoginId {
        #[cfg(not(target_os = "android"))]
        return LoginId(self.window.id().into());
        #[cfg(target_os = "android")]
        return self.window.id();
    }

    /// Whether winit's `window` is this login's; never on Android, whose logins are activities.
    #[cfg_attr(target_os = "android", allow(unused_variables))]
    pub(crate) fn owns(&self, window: WindowId) -> bool {
        #[cfg(not(target_os = "android"))]
        return self.window.id() == window;
        #[cfg(target_os = "android")]
        return false;
    }

    pub(crate) fn handle_window_event(&self, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::CloseRequested => return true,
            WindowEvent::Resized(size) => self.webview.resize(*size),
            WindowEvent::Focused(true) => {
                let _ = self.webview.focus();
            }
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
        });
        let script = format!("window.__polymerLoginFetch?.({message});");
        if let Err(error) = self.webview.evaluate_script(&script) {
            self.host.pending.resolve(id, Err(error.to_string()));
        }
    }
}

impl Drop for LoginWindowHost {
    fn drop(&mut self) {
        #[cfg(target_os = "android")]
        self.window.finish();
        self.host.pending.fail_all("the login window closed");
        let _ = self.host.events.send(LoginEvent::Closed);
    }
}

impl PageHost {
    fn allows(&self, uri: &str) -> bool {
        url::Url::parse(uri).is_ok_and(|url| {
            let origin = url.origin().ascii_serialization();
            self.page.origins.contains(&origin)
        })
    }

    fn receive(&self, message: PageMessage) {
        match message {
            PageMessage::Loaded => {
                let _ = self.events.send(LoginEvent::Loaded);
            }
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
