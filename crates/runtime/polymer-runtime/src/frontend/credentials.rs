use polymer_pluginhost::credentials::LoginSession;
use std::{collections::BTreeMap, sync::Arc};
use tokio::sync::mpsc;

/// What the GUI's login window needs to show a credential's login page.
#[derive(Clone, Debug)]
pub struct LoginPage {
    pub login: String,
    pub origins: Vec<String>,
    pub fields: BTreeMap<String, String>,
    pub stylesheet: Option<String>,
}

pub enum LoginEvent {
    /// The declared fields of a submitted form.
    Captured(BTreeMap<String, String>),
    /// A page on the credential's origins finished loading.
    Loaded,
    Closed,
}

/// An open login window: its events, its browser session, and a way to close it.
pub struct LoginWindow {
    pub events: mpsc::UnboundedReceiver<LoginEvent>,
    pub session: Arc<dyn LoginSession>,
    pub close: Box<dyn FnOnce() + Send>,
}

#[derive(actix::Message)]
#[rtype(result = "Result<LoginWindow, String>")]
pub struct Login {
    pub page: LoginPage,
}
