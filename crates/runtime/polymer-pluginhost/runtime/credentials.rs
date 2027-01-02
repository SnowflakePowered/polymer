use super::{PluginCancellationToken, PluginInvocationError, PluginRuntimeHandle};
use crate::{
    credentials::{
        CredentialStatus, CredentialSummary, CredentialsBinding, LoginSession, ReadableCredential,
        SessionBinding,
    },
    plugin::PluginInstance,
    runtime::js::ExtensionFunction,
};
use deno_core::{serde_v8, v8};
use polymer_library::credentials::StoredCredentials;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};
use tokio::sync::broadcast;

impl PluginRuntimeHandle {
    pub(super) async fn credentials_binding(
        &self,
        plugin: &dyn PluginInstance,
    ) -> CredentialsBinding {
        let mut readable = HashMap::new();
        let ids = plugin.credential_uses().iter().chain(
            plugin
                .credentials()
                .iter()
                .map(|declaration| &declaration.id),
        );
        for id in ids {
            let Some((declaring, declaration)) = self.registry().credential(id) else {
                continue;
            };
            let options = self.options(declaring.id()).await.unwrap_or_default();
            readable.insert(
                id.clone(),
                ReadableCredential {
                    display: declaration.display,
                    own: declaring.id() == plugin.id(),
                    options,
                },
            );
        }
        CredentialsBinding {
            plugin: plugin.id().to_owned(),
            plugin_display: plugin
                .meta()
                .name
                .clone()
                .unwrap_or_else(|| plugin.id().to_owned()),
            readable,
            state: self.state.credentials.clone(),
            session: None,
        }
    }

    /// The declaring plugin's options when a launch of `plugin_id` may use `credential`: the
    /// plugin lists it in `uses`, it is active, and the user let the plugin read it.
    pub async fn launch_credential(&self, plugin_id: &str, credential: &str) -> Option<Value> {
        let plugin = self.registry().plugin::<dyn PluginInstance>(plugin_id)?;
        if !plugin.credential_uses().iter().any(|id| id == credential) {
            return None;
        }
        let binding = self.credentials_binding(plugin.as_ref()).await;
        match binding.get(credential).await {
            Ok(value) => value.map(|mut value| value["options"].take()),
            Err(error) => {
                tracing::warn!(plugin = plugin_id, credential, %error, "could not read credential for launch");
                None
            }
        }
    }

    /// Asks the user for access to every credential of each configuration option that names
    /// some and is on, even if they denied it before, and turns the option off when they deny
    /// any. Lists the credentials left on in the layout's `credentials`.
    pub(super) async fn settle_credentials(
        &self,
        plugin: &dyn PluginInstance,
        layout: &mut Value,
    ) -> Result<(), PluginInvocationError> {
        let requested = layout["groups"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|group| {
                let options = group["options"].as_array().into_iter().flatten();
                options.filter_map(|option| {
                    let credentials = option["credentials"].as_array()?;
                    Some((
                        group["key"].as_str()?.to_owned(),
                        option["key"].as_str()?.to_owned(),
                        credentials
                            .iter()
                            .filter_map(|id| id.as_str().map(str::to_owned))
                            .collect::<Vec<_>>(),
                    ))
                })
            })
            .collect::<Vec<_>>();
        let mut enabled = Vec::<String>::new();
        for (group, key, credentials) in requested {
            if let Some(credential) = credentials
                .iter()
                .find(|credential| !plugin.credential_uses().contains(credential))
            {
                return Err(PluginInvocationError::new(
                    "TypeError",
                    "UNDECLARED_CREDENTIAL",
                    format!(
                        "option '{group}.{key}' names credential '{credential}', which the plugin does not use"
                    ),
                ));
            }
            if layout["values"][&group][&key] != Value::Bool(true) {
                continue;
            }
            if !self.grant_all(plugin, &credentials).await? {
                layout["values"][&group][&key] = Value::Bool(false);
                continue;
            }
            for credential in credentials {
                if !enabled.contains(&credential) {
                    enabled.push(credential);
                }
            }
        }
        layout["credentials"] = Value::from(enabled);
        Ok(())
    }

    /// Asks for each credential in turn, stopping at the first the user denies.
    async fn grant_all(
        &self,
        plugin: &dyn PluginInstance,
        credentials: &[String],
    ) -> Result<bool, PluginInvocationError> {
        let binding = self.credentials_binding(plugin).await;
        for credential in credentials {
            let (_, declaration) = self.declaring_plugin(credential)?;
            if !self
                .state
                .credentials
                .granted(&binding, credential, &declaration.display, true)
                .await
                .map_err(PluginInvocationError::worker)?
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Every declared credential and its current status. Never includes secrets.
    pub fn credentials(&self) -> Vec<CredentialSummary> {
        self.registry()
            .plugins::<dyn PluginInstance>()
            .iter()
            .flat_map(|plugin| {
                plugin.credentials().iter().map(|declaration| {
                    let state = self.state.credentials.snapshot.get(&declaration.id);
                    CredentialSummary {
                        id: declaration.id.clone(),
                        display: declaration.display.clone(),
                        plugin_id: plugin.id().to_owned(),
                        username: state.as_ref().map(|state| state.0.clone()),
                        status: state.map_or(CredentialStatus::SignedOut, |state| state.1),
                    }
                })
            })
            .collect()
    }

    /// Notified whenever a credential's status changes.
    pub fn subscribe_credentials(&self) -> broadcast::Receiver<()> {
        self.state.credentials.changes.subscribe()
    }

    /// Reads every declared credential's status, then validates active credentials once per
    /// process.
    pub async fn load_credentials(&self) -> Result<(), PluginInvocationError> {
        let state = &self.state.credentials;
        let store = state.store().await.map_err(PluginInvocationError::worker)?;
        let expired = store
            .expired()
            .await
            .map_err(PluginInvocationError::worker)?;
        let mut active = Vec::new();
        for summary in self.credentials() {
            let stored = store
                .secrets(&summary.id)
                .await
                .map_err(PluginInvocationError::worker)?;
            let status = match &stored {
                None => None,
                Some(_) if expired.contains(&summary.id) => Some(CredentialStatus::Expired),
                Some(_) => Some(CredentialStatus::Active),
            };
            state.publish(
                &summary.id,
                stored
                    .as_ref()
                    .zip(status)
                    .map(|(stored, status)| (stored.username.clone(), status)),
            );
            if let Some(stored) = stored.filter(|_| status == Some(CredentialStatus::Active)) {
                active.push((summary.id, stored));
            }
        }
        state
            .validated
            .get_or_init(|| async {
                for (id, stored) in active {
                    self.validate_credential(&id, stored).await;
                }
            })
            .await;
        Ok(())
    }

    async fn validate_credential(&self, id: &str, stored: StoredCredentials) {
        let username = stored.username.clone();
        let arguments = vec![
            Value::String(id.to_owned()),
            serde_json::json!({ "username": stored.username, "secrets": stored.secrets }),
        ];
        match self
            .call_credentials(id, "validate", arguments, None, self.cancellation_token())
            .await
        {
            Ok(Value::Bool(false)) => {
                let state = &self.state.credentials;
                match state.store().await {
                    Ok(store) => {
                        if let Err(error) = store.set_expired(id, true).await {
                            tracing::warn!(credential = id, %error, "could not mark credential expired");
                        }
                    }
                    Err(error) => {
                        tracing::warn!(credential = id, %error, "could not mark credential expired")
                    }
                }
                state.publish(id, Some((username, CredentialStatus::Expired)));
            }
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(credential = id, %error, "could not validate credential");
            }
        }
    }

    /// Runs the declaring plugin's `onAuthenticate` with fields captured by the login window
    /// and the window's session, then stores what it returns.
    pub async fn authenticate(
        &self,
        id: &str,
        captured: BTreeMap<String, String>,
        session: Arc<dyn LoginSession>,
        cancellation: PluginCancellationToken,
    ) -> Result<(), PluginInvocationError> {
        let arguments = vec![
            Value::String(id.to_owned()),
            serde_json::to_value(captured).map_err(PluginInvocationError::worker)?,
        ];
        let value = self
            .call_credentials(id, "authenticate", arguments, Some(session), cancellation)
            .await?;
        let stored: StoredCredentials =
            serde_json::from_value(value).map_err(PluginInvocationError::worker)?;
        let state = &self.state.credentials;
        let stored_failed = |error: polymer_library::credentials::CredentialError| {
            PluginInvocationError::new("Error", "CREDENTIAL_STORE_FAILED", error.to_string())
        };
        state
            .store()
            .await
            .map_err(stored_failed)?
            .store(id, &stored)
            .await
            .map_err(stored_failed)?;
        state.publish(id, Some((stored.username, CredentialStatus::Active)));
        Ok(())
    }

    /// The account's display name and avatar from the declaring plugin's optional `onUserInfo`,
    /// or `None` when the credential is not active or the plugin does not provide them.
    pub async fn user_info(&self, id: &str) -> Result<Option<Value>, PluginInvocationError> {
        self.declaring_plugin(id)?;
        let active = self
            .state
            .credentials
            .snapshot
            .get(id)
            .is_some_and(|state| state.1 == CredentialStatus::Active);
        if !active {
            return Ok(None);
        }
        let Some(stored) = self
            .state
            .credentials
            .store()
            .await
            .map_err(PluginInvocationError::worker)?
            .secrets(id)
            .await
            .map_err(PluginInvocationError::worker)?
        else {
            return Ok(None);
        };
        let arguments = vec![
            Value::String(id.to_owned()),
            serde_json::json!({ "username": stored.username, "secrets": stored.secrets }),
        ];
        let value = self
            .call_credentials(id, "userInfo", arguments, None, self.cancellation_token())
            .await?;
        Ok((!value.is_null()).then_some(value))
    }

    pub async fn logout(&self, id: &str) -> Result<(), PluginInvocationError> {
        self.declaring_plugin(id)?;
        let state = &self.state.credentials;
        state
            .store()
            .await
            .map_err(PluginInvocationError::worker)?
            .remove(id)
            .await
            .map_err(PluginInvocationError::worker)?;
        state.publish(id, None);
        Ok(())
    }

    fn declaring_plugin(
        &self,
        id: &str,
    ) -> Result<
        (
            Arc<dyn PluginInstance>,
            polymer_pluginmanifest::CredentialDeclaration,
        ),
        PluginInvocationError,
    > {
        self.registry().credential(id).ok_or_else(|| {
            PluginInvocationError::new(
                "NotFoundError",
                "UNKNOWN_CREDENTIAL",
                format!("unknown credential '{id}'"),
            )
        })
    }

    async fn call_credentials(
        &self,
        id: &str,
        method: &'static str,
        mut arguments: Vec<Value>,
        session: Option<Arc<dyn LoginSession>>,
        cancellation: PluginCancellationToken,
    ) -> Result<Value, PluginInvocationError> {
        let (plugin, declaration) = self.declaring_plugin(id)?;
        let mut worker = self
            .worker_options(plugin.as_ref(), Default::default(), None)
            .await?;
        worker.credentials.session = session.map(|session| SessionBinding {
            origins: declaration.origins,
            session,
        });
        arguments.insert(0, Value::String(plugin.entrypoint().to_string()));
        self.run_plugin_worker(
            plugin.clone(),
            worker,
            cancellation,
            async move |runtime, _| {
                let function = ExtensionFunction::get(runtime, "__polymerCredentials", method)
                    .map_err(PluginInvocationError::worker)?;
                let arguments = arguments
                    .iter()
                    .map(|argument| ExtensionFunction::argument(runtime, argument))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(PluginInvocationError::worker)?;
                let resolved = function
                    .call(runtime, &arguments)
                    .await
                    .map_err(PluginInvocationError::worker)?;
                deno_core::scope!(scope, runtime);
                let value = v8::Local::new(scope, resolved);
                serde_v8::from_v8(scope, value).map_err(PluginInvocationError::worker)
            },
        )
        .await
    }
}
