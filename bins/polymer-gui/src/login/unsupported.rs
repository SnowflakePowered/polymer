use super::LoginRequest;
use crate::{app::UserEvent, window_manager::EventLoopProxy};
use polymer_pluginhost::credentials::SessionRequest;
use winit::{
    event::WindowEvent,
    window::{Window, WindowId},
};

pub(crate) enum LoginWindowHost {}

impl LoginWindowHost {
    pub(crate) fn open(
        _window: Window,
        request: LoginRequest,
        _proxy: EventLoopProxy<UserEvent>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let message = "login windows are not available on this platform yet";
        let _ = request.reply.send(Err(message.to_owned()));
        Err(message.into())
    }

    pub(crate) fn id(&self) -> WindowId {
        match *self {}
    }

    pub(crate) fn handle_window_event(&self, _event: &WindowEvent) -> bool {
        match *self {}
    }

    pub(crate) fn fetch(&self, _id: u64, _request: SessionRequest) {
        match *self {}
    }
}
