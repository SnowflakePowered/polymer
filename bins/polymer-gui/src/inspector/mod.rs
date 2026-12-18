pub(crate) mod elements;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux::InspectorWebView;
#[cfg(target_os = "macos")]
use macos::InspectorWebView;
#[cfg(windows)]
use windows::InspectorWebView;

use serde::Deserialize;
use std::{
    cell::Cell,
    error::Error,
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};
use winit::{
    event::WindowEvent,
    window::{Window, WindowId},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InspectorTarget {
    web_socket_debugger_url: String,
    url: String,
}

const DEVTOOLS_FRONTEND_BASE: &str = concat!(
    "https://chrome-devtools-frontend.appspot.com/serve_rev/",
    "@3edf00b60c60c9248990a39a702ca4882809fe06/inspector.html",
);

pub(crate) struct InspectorWindow {
    webview: InspectorWebView,
    window: Window,
    bridge: elements::Bridge,
    revision: Cell<Option<u64>>,
}

impl InspectorWindow {
    pub(crate) fn open(
        window: Window,
        address: SocketAddr,
        shell: crate::shell::protocol::ShellInbox,
    ) -> Result<Self, Box<dyn Error>> {
        let target = Self::target(address)?;
        let bridge = elements::Bridge::start(target.web_socket_debugger_url, target.url, shell)?;
        let frontend = format!(
            "{DEVTOOLS_FRONTEND_BASE}?ws={}&experiments=true",
            bridge.websocket_target()
        );
        let webview = InspectorWebView::open(&window, frontend)?;
        window.set_visible(true);
        window.focus_window();
        Ok(Self {
            webview,
            window,
            bridge,
            revision: Cell::new(None),
        })
    }

    pub(crate) fn show(&self) {
        self.window.set_minimized(false);
        self.window.set_visible(true);
        self.window.focus_window();
    }

    pub(crate) fn id(&self) -> WindowId {
        self.window.id()
    }

    pub(crate) fn handle_window_event(&self, event: &WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.window.set_visible(false),
            WindowEvent::Resized(size) => self.webview.resize(*size),
            WindowEvent::ScaleFactorChanged { .. } => self.webview.resize(self.window.inner_size()),
            _ => {}
        }
    }

    pub(crate) fn document_updated(&self, revision: u64) {
        if self
            .revision
            .replace(Some(revision))
            .is_some_and(|old| old != revision)
        {
            self.bridge.document_updated();
        }
    }

    fn target(address: SocketAddr) -> Result<InspectorTarget, Box<dyn Error>> {
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(1))?;
        stream.set_read_timeout(Some(Duration::from_secs(1)))?;
        stream.write_all(
            format!("GET /json HTTP/1.0\r\nHost: {address}\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )?;
        let mut response = Vec::new();
        stream.read_to_end(&mut response)?;
        let body = response
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .map(|offset| &response[offset + 4..])
            .ok_or("Deno inspector returned an invalid HTTP response")?;
        let targets: Vec<InspectorTarget> = serde_json::from_slice(body)?;
        targets
            .into_iter()
            .next()
            .ok_or_else(|| "Deno inspector has no active Blitz target".into())
    }
}
