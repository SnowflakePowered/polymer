use super::animated_images::AnimatedSources;
use super::urls::{ResolvedAsset, ShellUrls};
use blitz_traits::net::{Bytes, NetHandler, NetProvider, NetWaker, Request};
use blitz_traits::shell::{ClipboardError, ShellProvider};
#[cfg(not(target_os = "android"))]
use parking_lot::Mutex;
use std::sync::Arc;

/// Asset urls whose latest fetch failed. Blitz drops these failures, so the
/// shell keeps them for script to fire `error` on images that cannot load.
#[derive(Default)]
pub(crate) struct FailedFetches(dashmap::DashSet<String>);

impl FailedFetches {
    fn settle(&self, url: &str, loaded: bool) {
        if loaded {
            self.0.remove(url);
        } else {
            self.0.insert(url.to_owned());
        }
    }

    pub(crate) fn contains(&self, url: &str) -> bool {
        self.0.contains(url)
    }
}

pub(super) struct ShellNetProvider {
    remote: super::remote::RemoteFetcher,
    waker: Arc<dyn NetWaker>,
    urls: Arc<ShellUrls>,
    animated: Arc<AnimatedSources>,
    failed: Arc<FailedFetches>,
}

impl ShellNetProvider {
    pub(super) fn new(
        waker: Arc<dyn NetWaker>,
        urls: Arc<ShellUrls>,
        animated: Arc<AnimatedSources>,
        failed: Arc<FailedFetches>,
    ) -> Self {
        Self {
            remote: super::remote::RemoteFetcher::new(waker.clone()),
            waker,
            urls,
            animated,
            failed,
        }
    }
}

struct CompletedAssetHandler {
    handler: Box<dyn NetHandler>,
    requested: String,
    waker: Arc<dyn NetWaker>,
    doc_id: usize,
    animated: Arc<AnimatedSources>,
    failed: Arc<FailedFetches>,
}

impl NetHandler for CompletedAssetHandler {
    fn bytes(self: Box<Self>, _resolved_url: String, bytes: Bytes) {
        self.animated.observe(&self.requested, &bytes);
        self.failed.settle(&self.requested, true);
        self.handler.bytes(self.requested, bytes);
        self.waker.wake(self.doc_id);
    }

    fn error(self: Box<Self>, _url: String, error: String) {
        self.failed.settle(&self.requested, false);
        self.handler.error(self.requested, error);
        self.waker.wake(self.doc_id);
    }
}

impl NetProvider for ShellNetProvider {
    fn fetch(&self, doc_id: usize, mut request: Request, handler: Box<dyn NetHandler>) {
        #[cfg(target_os = "macos")]
        if request.url.scheme() == super::symbols::SymbolImage::SCHEME {
            let waker = self.waker.clone();
            rayon::spawn(move || {
                let bytes = super::symbols::SymbolImage::from_url(&request.url)
                    .and_then(|symbol| symbol.png())
                    .unwrap_or_default();
                handler.bytes(request.url.to_string(), Bytes::from(bytes));
                waker.wake(doc_id);
            });
            return;
        }
        let requested = request.url.to_string();
        match self.urls.locate(&request.url) {
            None => {
                tracing::warn!(url = %request.url, "polymer: unresolvable shell asset");
                self.failed.settle(&requested, false);
                handler.bytes(requested, Bytes::new());
                self.waker.wake(doc_id);
            }
            Some(ResolvedAsset::Archived(bytes)) => {
                let bytes = Bytes::from(bytes);
                self.animated.observe(&requested, &bytes);
                self.failed.settle(&requested, true);
                handler.bytes(requested, bytes);
                self.waker.wake(doc_id);
            }
            Some(ResolvedAsset::Remote(url)) => {
                request.url = url;
                self.remote.fetch(
                    doc_id,
                    request,
                    Box::new(CompletedAssetHandler {
                        handler,
                        requested,
                        waker: self.waker.clone(),
                        doc_id,
                        animated: self.animated.clone(),
                        failed: self.failed.clone(),
                    }),
                );
            }
            Some(ResolvedAsset::File(path)) => {
                let waker = self.waker.clone();
                let animated = self.animated.clone();
                let failed = self.failed.clone();
                rayon::spawn(move || {
                    let read = std::fs::read(&path);
                    failed.settle(&requested, read.is_ok());
                    let bytes = match read {
                        Ok(bytes) => Bytes::from(bytes),
                        Err(error) => {
                            tracing::warn!(url = %requested, %error, "polymer: loading shell asset failed");
                            Bytes::new()
                        }
                    };
                    animated.observe(&requested, &bytes);
                    handler.bytes(requested, bytes);
                    waker.wake(doc_id);
                });
            }
        }
    }
}

pub(super) struct NativeShellProvider {
    proxy: crate::window_manager::EventLoopProxy<crate::app::UserEvent>,
    shell: crate::shell::protocol::ShellInbox,
    #[cfg(target_os = "android")]
    local_storage: Option<polymer_deno::webstorage::LocalStorage>,
    #[cfg(target_os = "android")]
    ime_revision: Arc<std::sync::atomic::AtomicU64>,
    #[cfg(not(target_os = "android"))]
    clipboard: Mutex<Option<arboard::Clipboard>>,
}

impl NativeShellProvider {
    pub(super) fn new(
        proxy: crate::window_manager::EventLoopProxy<crate::app::UserEvent>,
        shell: crate::shell::protocol::ShellInbox,
        #[cfg(target_os = "android")] local_storage: Option<polymer_deno::webstorage::LocalStorage>,
    ) -> Self {
        Self {
            proxy,
            shell,
            #[cfg(target_os = "android")]
            local_storage,
            #[cfg(target_os = "android")]
            ime_revision: Arc::default(),
            #[cfg(not(target_os = "android"))]
            clipboard: Mutex::new(arboard::Clipboard::new().ok()),
        }
    }

    fn send(&self, command: crate::window_manager::WindowCommand) {
        let _ = self
            .proxy
            .send_event(crate::commands::UserEvent::Window(command));
    }
}

impl ShellProvider for NativeShellProvider {
    fn request_redraw(&self) {
        self.shell.wake();
    }

    fn set_cursor(&self, icon: Option<cursor_icon::CursorIcon>) {
        self.send(crate::window_manager::WindowCommand::SetCursor(icon));
    }

    fn set_window_title(&self, title: String) {
        self.send(crate::window_manager::WindowCommand::SetTitle(title));
    }

    fn set_ime_enabled(&self, is_enabled: bool) {
        #[cfg(target_os = "android")]
        {
            use std::sync::atomic::Ordering;
            let revision = self.ime_revision.fetch_add(1, Ordering::SeqCst) + 1;
            if is_enabled && let Some(storage) = self.local_storage.clone() {
                let current = self.ime_revision.clone();
                let proxy = self.proxy.clone();
                tokio::spawn(async move {
                    let enabled = !matches!(
                        storage
                            .get_item("Polymer.systemKeyboard")
                            .await
                            .ok()
                            .flatten()
                            .as_deref(),
                        Some("false" | "off")
                    );
                    if current.load(Ordering::SeqCst) == revision {
                        let _ = proxy.send_event(crate::commands::UserEvent::Window(
                            crate::window_manager::WindowCommand::SetImeEnabled(enabled),
                        ));
                    }
                });
                return;
            }
        }
        self.send(crate::window_manager::WindowCommand::SetImeEnabled(
            is_enabled,
        ));
    }

    fn set_ime_cursor_area(&self, x: f32, y: f32, width: f32, height: f32) {
        self.send(crate::window_manager::WindowCommand::SetImeCursorArea {
            x,
            y,
            width,
            height,
        });
    }

    #[cfg(target_os = "android")]
    fn request_clipboard_text(&self) -> Result<(), ClipboardError> {
        Err(ClipboardError)
    }

    #[cfg(target_os = "android")]
    fn set_clipboard_text(&self, _text: String) -> Result<(), ClipboardError> {
        Err(ClipboardError)
    }

    #[cfg(not(target_os = "android"))]
    fn request_clipboard_text(&self) -> Result<(), ClipboardError> {
        let text = self
            .clipboard
            .lock()
            .as_mut()
            .ok_or(ClipboardError)?
            .get_text()
            .map_err(|_| ClipboardError)?;
        self.shell
            .send(crate::shell::protocol::ShellCommand::Input {
                sequence: None,
                window: None,
                input: crate::shell::protocol::ShellInput::Paste(text),
            });
        Ok(())
    }

    #[cfg(not(target_os = "android"))]
    fn set_clipboard_text(&self, text: String) -> Result<(), ClipboardError> {
        self.clipboard
            .lock()
            .as_mut()
            .ok_or(ClipboardError)?
            .set_text(text)
            .map_err(|_| ClipboardError)
    }
}
