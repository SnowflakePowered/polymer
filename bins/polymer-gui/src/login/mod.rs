//! Native login windows for credentials: the service's real login page in an ephemeral
//! webview, with the host's capture script.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(windows, target_os = "macos"))]
mod session;
#[cfg(any(windows, target_os = "macos"))]
mod webview;
#[cfg(any(windows, target_os = "macos"))]
pub(crate) use webview::LoginWindowHost;
#[cfg(not(any(windows, target_os = "macos")))]
mod unsupported;
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) use unsupported::LoginWindowHost;

use crate::{app::UserEvent, window_manager::EventLoopProxy};
use polymer_pluginhost::credentials::{CredentialFuture, GrantPrompt, SessionRequest};
use polymer_runtime::frontend::credentials::{LoginPage, LoginWindow};
use tokio::sync::oneshot;
use winit::window::WindowId;

pub(crate) struct LoginRequest {
    pub(crate) page: LoginPage,
    pub(crate) reply: oneshot::Sender<Result<LoginWindow, String>>,
}

impl std::fmt::Debug for LoginRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LoginRequest")
            .field("login", &self.page.login)
            .finish_non_exhaustive()
    }
}

#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub(crate) enum LoginCommand {
    Fetch {
        window: WindowId,
        id: u64,
        request: SessionRequest,
    },
    Close(WindowId),
}

impl std::fmt::Debug for LoginCommand {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Fetch { window, id, .. } => formatter
                .debug_struct("Fetch")
                .field("window", window)
                .field("id", id)
                .finish_non_exhaustive(),
            Self::Close(window) => formatter.debug_tuple("Close").field(window).finish(),
        }
    }
}

pub(crate) struct GrantRequest {
    pub(crate) plugin: String,
    pub(crate) credential: String,
    pub(crate) reply: oneshot::Sender<bool>,
}

impl std::fmt::Debug for GrantRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GrantRequest")
            .field("plugin", &self.plugin)
            .field("credential", &self.credential)
            .finish_non_exhaustive()
    }
}

/// Asks the user, in a modal over the shell window, whether a plugin may read a credential.
pub(crate) struct GrantDialog {
    pub(crate) proxy: EventLoopProxy<UserEvent>,
}

impl GrantPrompt for GrantDialog {
    fn ask(&self, plugin: String, credential: String) -> CredentialFuture<Option<bool>> {
        let (reply, answer) = oneshot::channel();
        let _ = self.proxy.send_event(UserEvent::Grant(GrantRequest {
            plugin,
            credential,
            reply,
        }));
        Box::pin(async move { answer.await.ok() })
    }
}
