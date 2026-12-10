//! Credentials for external services, read by plugins through `polymer:credentials`.

mod bindings;
pub(crate) use bindings::extension;

use dashmap::DashMap;
use polymer_library::credentials::{CredentialError, CredentialStore, StoredCredentials};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, HashMap},
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::{Arc, OnceLock},
};
use tokio::sync::{OnceCell, broadcast};

pub type CredentialFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// A request `onAuthenticate` makes with the login window's session.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SessionRequest {
    pub url: String,
    pub method: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct SessionResponse {
    pub status: u16,
    pub url: String,
    pub text: String,
}

/// The browser session of an open login window.
pub trait LoginSession: Send + Sync {
    fn fetch(&self, request: SessionRequest) -> CredentialFuture<Result<SessionResponse, String>>;
}

/// Asks the user whether a plugin may read a credential.
pub trait GrantPrompt: Send + Sync {
    /// Resolves `None` when the user gave no answer, which denies only this request.
    fn ask(&self, plugin: String, credential: String) -> CredentialFuture<Option<bool>>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CredentialStatus {
    Active,
    Expired,
    SignedOut,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialSummary {
    pub id: String,
    pub display: String,
    pub plugin_id: String,
    pub username: Option<String>,
    pub status: CredentialStatus,
}

/// Credential state shared by every plugin runtime of the process.
pub struct CredentialState {
    root: PathBuf,
    store: OnceCell<CredentialStore>,
    pub(crate) snapshot: DashMap<String, (String, CredentialStatus)>,
    prompt: OnceLock<Arc<dyn GrantPrompt>>,
    prompting: tokio::sync::Mutex<()>,
    pub(crate) changes: broadcast::Sender<()>,
    pub(crate) validated: OnceCell<()>,
}

impl CredentialState {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            store: OnceCell::new(),
            snapshot: DashMap::new(),
            prompt: OnceLock::new(),
            prompting: tokio::sync::Mutex::new(()),
            changes: broadcast::channel(16).0,
            validated: OnceCell::new(),
        }
    }

    pub(crate) async fn store(&self) -> Result<&CredentialStore, CredentialError> {
        self.store
            .get_or_try_init(|| CredentialStore::open(&self.root))
            .await
    }

    /// Installs the host prompt asking whether a plugin may read a credential.
    pub fn set_prompt(&self, prompt: Arc<dyn GrantPrompt>) {
        let _ = self.prompt.set(prompt);
    }

    pub(crate) fn publish(&self, id: &str, state: Option<(String, CredentialStatus)>) {
        match state {
            Some(state) => self.snapshot.insert(id.to_owned(), state),
            None => self.snapshot.remove(id).map(|(_, state)| state),
        };
        let _ = self.changes.send(());
    }

    /// Whether the user lets the binding's plugin read `credential`, asking when they have not
    /// answered, or when `ask_denied` and they denied it before.
    pub(crate) async fn granted(
        &self,
        binding: &CredentialsBinding,
        credential: &str,
        display: &str,
        ask_denied: bool,
    ) -> Result<bool, CredentialError> {
        let _prompting = self.prompting.lock().await;
        let store = self.store().await?;
        if let Some(granted) = store
            .grant(&binding.plugin, credential)
            .await?
            .filter(|granted| *granted || !ask_denied)
        {
            return Ok(granted);
        }
        let Some(prompt) = self.prompt.get() else {
            return Ok(false);
        };
        let Some(granted) = prompt
            .ask(binding.plugin_display.clone(), display.to_owned())
            .await
        else {
            return Ok(false);
        };
        store
            .set_grant(&binding.plugin, credential, granted)
            .await?;
        Ok(granted)
    }
}

#[derive(Clone)]
pub(crate) struct SessionBinding {
    pub(crate) origins: Vec<String>,
    pub(crate) session: Arc<dyn LoginSession>,
}

/// One credential a worker's plugin may read, with its declaring plugin's options.
#[derive(Clone)]
pub(crate) struct ReadableCredential {
    pub(crate) display: String,
    pub(crate) own: bool,
    pub(crate) options: Map<String, Value>,
}

#[derive(Clone)]
pub(crate) struct CredentialsBinding {
    pub(crate) plugin: String,
    pub(crate) plugin_display: String,
    pub(crate) readable: HashMap<String, ReadableCredential>,
    pub(crate) state: Arc<CredentialState>,
    pub(crate) session: Option<SessionBinding>,
}

impl CredentialsBinding {
    pub(crate) async fn get(&self, id: &str) -> Result<Option<Value>, CredentialError> {
        let Some(readable) = self.readable.get(id) else {
            return Ok(None);
        };
        let store = self.state.store().await?;
        if store.expired().await?.contains(id) {
            return Ok(None);
        }
        let Some(StoredCredentials { username, secrets }) = store.secrets(id).await? else {
            return Ok(None);
        };
        if !readable.own
            && !self
                .state
                .granted(self, id, &readable.display, false)
                .await?
        {
            return Ok(None);
        }
        Ok(Some(serde_json::json!({
            "username": username,
            "secrets": secrets,
            "options": readable.options,
        })))
    }
}
