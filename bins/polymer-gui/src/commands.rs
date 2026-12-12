//! Typed commands crossing the Deno shell and native event-loop boundary.

use crate::window_manager::WindowCommand;

#[derive(Debug)]
pub(crate) enum UserEvent {
    Window(WindowCommand),
    InspectorWindowRequested {
        address: std::net::SocketAddr,
    },
    LoginWindowRequested(crate::login::LoginRequest),
    /// Script opened a window for the shell document in `slot`.
    ShellWindowRequested {
        slot: u8,
        title: String,
        width: u32,
        height: u32,
        titlebar: bool,
        buttons: bool,
    },
    #[cfg_attr(not(windows), allow(dead_code))]
    Login(crate::login::LoginCommand),
    Grant(crate::login::GrantRequest),
    Prompt(polymer_composition::overlay::PromptAction),
    /// Interrupts native waiting so the main-thread Actix executor can run.
    WakeActors,
}

#[derive(Debug)]
pub(crate) struct ShellDocumentSource {
    pub(crate) html: String,
    pub(crate) base_url: String,
    pub(crate) theme: crate::shell::document::ThemeLocation,
}
