use super::LoginCommand;
use crate::{app::UserEvent, window_manager::EventLoopProxy};
use dashmap::DashMap;
use polymer_pluginhost::credentials::{
    CredentialFuture, LoginSession, SessionRequest, SessionResponse,
};
use polymer_runtime::frontend::credentials::{LoginEvent, LoginWindow};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use tokio::sync::{mpsc::UnboundedReceiver, oneshot};
use winit::window::WindowId;

type FetchReply = oneshot::Sender<Result<SessionResponse, String>>;

/// In-page fetches waiting for the login page to answer.
#[derive(Clone, Default)]
pub(crate) struct PendingFetches(Arc<DashMap<u64, FetchReply>>);

impl PendingFetches {
    pub(crate) fn resolve(&self, id: u64, result: Result<SessionResponse, String>) {
        if let Some((_, reply)) = self.0.remove(&id) {
            let _ = reply.send(result);
        }
    }

    pub(crate) fn fail_all(&self, reason: &str) {
        let ids = self.0.iter().map(|entry| *entry.key()).collect::<Vec<_>>();
        for id in ids {
            self.resolve(id, Err(reason.to_owned()));
        }
    }
}

/// A login window's browser session, served on the event loop thread.
pub(crate) struct WindowSession {
    window: WindowId,
    proxy: EventLoopProxy<UserEvent>,
    pending: PendingFetches,
    next: AtomicU64,
}

impl LoginSession for WindowSession {
    fn fetch(&self, request: SessionRequest) -> CredentialFuture<Result<SessionResponse, String>> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (reply, response) = oneshot::channel();
        self.pending.0.insert(id, reply);
        let sent = self.proxy.send_event(UserEvent::Login(LoginCommand::Fetch {
            window: self.window,
            id,
            request,
        }));
        if sent.is_err() {
            self.pending
                .resolve(id, Err("the login window is gone".to_owned()));
        }
        Box::pin(async move {
            response
                .await
                .map_err(|_| "the login window closed".to_owned())?
        })
    }
}

impl WindowSession {
    /// The runtime's side of a newly opened login window.
    pub(crate) fn connect(
        window: WindowId,
        proxy: EventLoopProxy<UserEvent>,
        pending: PendingFetches,
        events: UnboundedReceiver<LoginEvent>,
    ) -> LoginWindow {
        let session = Arc::new(Self {
            window,
            proxy: proxy.clone(),
            pending,
            next: AtomicU64::new(1),
        });
        LoginWindow {
            events,
            session,
            close: Box::new(move || {
                let _ = proxy.send_event(UserEvent::Login(LoginCommand::Close(window)));
            }),
        }
    }
}
