use super::*;
use crate::login::{LoginCommand, LoginRequest, LoginWindowHost};

impl ShellCoordinator {
    pub(in crate::app) fn request_login_window(&self, request: LoginRequest) {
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

    pub(in crate::app) fn accept_login_window(&mut self, window: Window, request: LoginRequest) {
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
        let Some(index) = self.logins.iter().position(|login| login.id() == window) else {
            return false;
        };
        if self.logins[index].handle_window_event(event) {
            self.logins.remove(index);
        }
        true
    }

    pub(in crate::app) fn handle_login_command(&mut self, command: LoginCommand) {
        match command {
            LoginCommand::Fetch {
                window,
                id,
                request,
            } => {
                if let Some(login) = self.logins.iter().find(|login| login.id() == window) {
                    login.fetch(id, request);
                }
            }
            LoginCommand::Close(window) => self.logins.retain(|login| login.id() != window),
        }
    }
}
