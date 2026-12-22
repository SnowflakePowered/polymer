use super::*;
use crate::login::{LoginCommand, LoginRequest, LoginSurface, LoginWindowHost};

impl ShellCoordinator {
    pub(in crate::app) fn request_login_window(&self, request: LoginRequest) {
        #[cfg(target_os = "android")]
        return crate::login::LoginActivity::start(request, self.proxy.clone());
        #[cfg(not(target_os = "android"))]
        if let Err(error) = self
            .proxy
            .send_event(UserEvent::LoginWindowRequested(request))
            && let UserEvent::LoginWindowRequested(request) = error.0
        {
            let _ = request
                .reply
                .send(Err("the event loop is unavailable".to_owned()));
        }
    }

    pub(in crate::app) fn accept_login_window(
        &mut self,
        window: LoginSurface,
        request: LoginRequest,
    ) {
        match LoginWindowHost::open(window, request, self.proxy.clone()) {
            Ok(login) => self.logins.push(login),
            Err(error) => tracing::error!(%error, "polymer: opening a login window failed"),
        }
    }

    pub(in crate::app) fn handle_login_window_event(
        &mut self,
        window: winit::window::WindowId,
        event: &winit::event::WindowEvent,
    ) -> bool {
        let Some(index) = self.logins.iter().position(|login| login.owns(window)) else {
            return false;
        };
        if self.logins[index].handle_window_event(event) {
            self.logins.remove(index);
        }
        true
    }

    pub(in crate::app) fn handle_login_command(&mut self, command: LoginCommand) {
        match command {
            LoginCommand::Fetch { login, id, request } => {
                if let Some(open) = self.logins.iter().find(|open| open.id() == login) {
                    open.fetch(id, request);
                }
            }
            LoginCommand::Close(login) => self.logins.retain(|open| open.id() != login),
            #[cfg(target_os = "android")]
            LoginCommand::Opened(activity, request) => self.accept_login_window(activity, request),
        }
    }
}
