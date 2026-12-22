//! Native login windows for credentials: the service's real login page in an ephemeral
//! webview, with the host's capture script.

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "macos")]
mod macos;
mod session;
mod webview;
#[cfg(target_os = "android")]
pub(crate) use android::LoginActivity;
pub(crate) use webview::LoginWindowHost;

/// What a login page shows in: a window of its own, or on Android an activity of its own.
#[cfg(not(target_os = "android"))]
pub(crate) type LoginSurface = winit::window::Window;
#[cfg(target_os = "android")]
pub(crate) type LoginSurface = LoginActivity;

/// Names an open login page. On Android, where winit's windows share one id, it is the
/// activity's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LoginId(u64);

use crate::{app::UserEvent, window_manager::EventLoopProxy};
use polymer_pluginhost::credentials::{CredentialFuture, GrantPrompt, SessionRequest};
use polymer_runtime::frontend::credentials::{LoginPage, LoginWindow};
use tokio::sync::oneshot;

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

pub(crate) enum LoginCommand {
    Fetch {
        login: LoginId,
        id: u64,
        request: SessionRequest,
    },
    Close(LoginId),
    /// The activity for a login page exists, so the page can open in it.
    #[cfg(target_os = "android")]
    Opened(LoginActivity, LoginRequest),
}

impl std::fmt::Debug for LoginCommand {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Fetch { login, id, .. } => formatter
                .debug_struct("Fetch")
                .field("login", login)
                .field("id", id)
                .finish_non_exhaustive(),
            Self::Close(login) => formatter.debug_tuple("Close").field(login).finish(),
            #[cfg(target_os = "android")]
            Self::Opened(activity, request) => formatter
                .debug_tuple("Opened")
                .field(activity)
                .field(request)
                .finish(),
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
