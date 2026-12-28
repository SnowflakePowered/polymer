//! Typed commands crossing the Deno shell and native event-loop boundary.

use crate::window_manager::WindowCommand;

#[derive(Debug)]
pub(crate) enum UserEvent {
    Window(WindowCommand),
    InspectorWindowRequested {
        address: std::net::SocketAddr,
    },
    /// A login page wants a window; Android opens an activity instead.
    #[cfg_attr(target_os = "android", allow(dead_code))]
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
    GuestChanged,
    SessionClosed,
    /// The window a running session embeds the shell in appeared or went away.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    SessionWindowChanged,
    /// Input on, or a new size of, the window a running session embeds the shell in.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    SessionWindow(polymer_composition::ShellWindowEvent),
}

#[derive(Debug)]
pub(crate) struct ShellDocumentSource {
    pub(crate) html: String,
    pub(crate) base_url: String,
    pub(crate) theme: crate::shell::document::ThemeLocation,
}
