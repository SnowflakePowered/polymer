//! Secrets from keyservers, read by plugins through `polymer:secrets` as placeholders that
//! outgoing requests to the secret's hosts carry in place of the real values.

mod bindings;
pub(crate) use bindings::extension;

use base64::Engine;
use blake2::Digest;
use dashmap::DashMap;
use deno_error::JsErrorBox;
use polymer_distribution::SignedArchive;
use polymer_pluginmanifest::{PackageSource, SecretDeclaration};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock, OnceLock},
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

const PREFIX: &str = "polymer-secret-";
const TOKEN: usize = PREFIX.len() + 32;
const REFRESH_INTERVAL: Duration = Duration::from_secs(60);

static STATE: LazyLock<SecretState> = LazyLock::new(SecretState::new);

/// A secret in locked memory that is unreadable except while it is revealed.
struct LockedSecret(parking_lot::Mutex<seckey::SecBytes>);

impl LockedSecret {
    fn new(value: &str) -> Self {
        let bytes = seckey::SecBytes::with(value.len().max(1), |buffer| {
            buffer[..value.len()].copy_from_slice(value.as_bytes())
        });
        Self(parking_lot::Mutex::new(bytes))
    }

    fn reveal(&self) -> Zeroizing<String> {
        let bytes = self.0.lock();
        let bytes = bytes.read();
        let text = std::str::from_utf8(&bytes)
            .unwrap_or_default()
            .trim_end_matches('\0');
        Zeroizing::new(text.to_owned())
    }
}

struct Placeholder {
    value: LockedSecret,
    hosts: Arc<[String]>,
    expires: Instant,
}

impl Placeholder {
    fn allows(&self, authority: &str) -> bool {
        let host = authority
            .rsplit_once(':')
            .map_or(authority, |(host, _)| host);
        self.hosts
            .iter()
            .any(|allowed| allowed == authority || allowed == host)
    }
}

struct Session {
    placeholders: BTreeMap<String, String>,
    expires: Instant,
    stale: bool,
}

#[derive(Default)]
struct Slot {
    session: Option<Session>,
    attempted: Option<Instant>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Attestation {
    secrets: BTreeMap<String, BTreeMap<String, Zeroizing<String>>>,
    expires_at: u64,
}

/// Secrets of every plugin runtime in the process. Fetch's request hook has no access to a
/// runtime's state, so placeholders are resolved here.
pub struct SecretState {
    client: reqwest::Client,
    debug_key: OnceLock<LockedSecret>,
    sessions: DashMap<(String, String), Arc<tokio::sync::Mutex<Slot>>>,
    placeholders: DashMap<String, Placeholder>,
}

/// The secrets a worker's plugin declares, and the package it attests with.
#[derive(Clone)]
pub(crate) struct SecretsBinding {
    pub(crate) plugin: String,
    pub(crate) declared: BTreeMap<String, SecretDeclaration>,
    pub(crate) source: PackageSource,
}

impl SecretState {
    fn new() -> Self {
        let roots = webpki_root_certs::TLS_SERVER_ROOT_CERTS
            .iter()
            .filter_map(|certificate| reqwest::Certificate::from_der(certificate).ok());
        Self {
            client: reqwest::Client::builder()
                .tls_certs_only(roots)
                .pool_max_idle_per_host(0)
                .user_agent(format!("PolymerPluginHost/{}", env!("CARGO_PKG_VERSION")))
                .build()
                .expect("the keyserver client uses only built-in roots"),
            debug_key: OnceLock::new(),
            sessions: DashMap::new(),
            placeholders: DashMap::new(),
        }
    }

    pub fn global() -> &'static Self {
        &STATE
    }

    /// Sets the minisign secret key that unpacked plugins attest with. Without one, the
    /// `POLYMER_DEBUG_PRIV_KEY` environment variable holds the key.
    pub fn set_debug_key(&self, key: String) {
        let key = Zeroizing::new(key);
        let _ = self.debug_key.set(LockedSecret::new(&key));
    }

    /// The fields of the secret `id` as placeholders, attesting with its keyserver when the
    /// plugin has no current session.
    pub(crate) async fn get(
        &self,
        binding: &SecretsBinding,
        id: &str,
    ) -> Option<BTreeMap<String, String>> {
        let declaration = binding.declared.get(id)?;
        let slot = self
            .sessions
            .entry((binding.plugin.clone(), id.to_owned()))
            .or_default()
            .clone();
        let mut slot = slot.lock().await;
        let now = Instant::now();
        let needed = slot
            .session
            .as_ref()
            .is_none_or(|session| session.expires <= now || session.stale);
        let due = slot
            .attempted
            .is_none_or(|attempted| now - attempted >= REFRESH_INTERVAL);
        if needed && due {
            slot.attempted = Some(now);
            match self.attest(binding, id, declaration).await {
                Ok(attestation) => self.store(&mut slot.session, id, declaration, attestation),
                Err(error) => {
                    tracing::warn!(plugin = binding.plugin, secret = id, %error, "keyserver attestation failed")
                }
            }
        }
        slot.session
            .as_ref()
            .filter(|session| session.expires > now)
            .map(|session| session.placeholders.clone())
    }

    /// Marks the plugin's session for `id` stale, so the next `get` attests again.
    pub(crate) async fn invalidate(&self, plugin: &str, id: &str) {
        let Some(slot) = self
            .sessions
            .get(&(plugin.to_owned(), id.to_owned()))
            .map(|slot| slot.clone())
        else {
            return;
        };
        if let Some(session) = slot.lock().await.session.as_mut() {
            session.stale = true;
        }
    }

    fn store(
        &self,
        session: &mut Option<Session>,
        id: &str,
        declaration: &SecretDeclaration,
        mut attestation: Attestation,
    ) {
        let Some(mut fields) = attestation.secrets.remove(id) else {
            tracing::warn!(secret = id, "keyserver response is missing the secret");
            return;
        };
        let remaining = Duration::from_secs(attestation.expires_at)
            .saturating_sub(std::time::UNIX_EPOCH.elapsed().unwrap_or_default());
        let expires = Instant::now() + remaining;
        let hosts: Arc<[String]> = declaration.hosts.clone().into();
        let previous = session
            .take()
            .map(|session| session.placeholders)
            .unwrap_or_default();
        let mut placeholders = BTreeMap::new();
        for field in &declaration.fields {
            let Some(value) = fields.remove(field) else {
                tracing::warn!(secret = id, field, "keyserver response is missing a field");
                return;
            };
            let token = previous
                .get(field)
                .cloned()
                .unwrap_or_else(|| format!("{PREFIX}{}", uuid::Uuid::new_v4().simple()));
            self.placeholders.insert(
                token.clone(),
                Placeholder {
                    value: LockedSecret::new(&value),
                    hosts: hosts.clone(),
                    expires,
                },
            );
            placeholders.insert(field.clone(), token);
        }
        *session = Some(Session {
            placeholders,
            expires,
            stale: false,
        });
    }

    async fn attest(
        &self,
        binding: &SecretsBinding,
        id: &str,
        declaration: &SecretDeclaration,
    ) -> Result<Attestation, String> {
        let keyserver = &declaration.keyserver;
        let (path, body) = match &binding.source {
            PackageSource::Archive(archive) => {
                let signed =
                    SignedArchive::split(archive.bytes()).map_err(|error| error.to_string())?;
                let hash = blake2::Blake2b512::digest(signed.archive());
                let body = serde_json::json!({
                    "hash": base64::engine::general_purpose::STANDARD.encode(hash),
                    "signature": signed.signature(),
                    "secrets": [id],
                });
                ("v1/attest", body)
            }
            PackageSource::Directory(_) => (
                "v1/attest/debug",
                self.debug_request(binding, id, keyserver).await?,
            ),
        };
        let url = keyserver.join(path).map_err(|error| error.to_string())?;
        let response = self
            .client
            .post(url)
            .json(&body)
            .send()
            .await
            .map_err(|error| error.to_string())?;
        if !response.status().is_success() {
            let status = response.status();
            return Err(format!(
                "{status}: {}",
                response.text().await.unwrap_or_default()
            ));
        }
        response.json().await.map_err(|error| error.to_string())
    }

    /// Signs a fresh keyserver nonce with the debug key, binding it to the plugin and keyserver.
    async fn debug_request(
        &self,
        binding: &SecretsBinding,
        id: &str,
        keyserver: &url::Url,
    ) -> Result<serde_json::Value, String> {
        let key = match self.debug_key.get() {
            Some(key) => key.reveal(),
            None => Zeroizing::new(std::env::var("POLYMER_DEBUG_PRIV_KEY").map_err(|_| {
                "unpacked plugins need --debug-priv-key or POLYMER_DEBUG_PRIV_KEY".to_owned()
            })?),
        };
        #[derive(Deserialize)]
        struct Nonce {
            nonce: String,
        }
        let nonce = self
            .client
            .get(
                keyserver
                    .join("v1/nonce")
                    .map_err(|error| error.to_string())?,
            )
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|error| error.to_string())?
            .json::<Nonce>()
            .await
            .map_err(|error| error.to_string())?
            .nonce;
        let secret = minisign::SecretKeyBox::from_string(&key)
            .and_then(minisign::SecretKeyBox::into_unencrypted_secret_key)
            .map_err(|error| error.to_string())?;
        let comment = format!(
            "id={} keyserver={}",
            binding.plugin,
            keyserver.origin().ascii_serialization()
        );
        let signature = minisign::sign(None, &secret, nonce.as_bytes(), Some(&comment), None)
            .map_err(|error| error.to_string())?
            .into_string();
        Ok(serde_json::json!({
            "id": binding.plugin,
            "nonce": nonce,
            "signature": signature,
            "secrets": [id],
        }))
    }

    /// Fetch's request hook: replaces placeholders in the path, query and headers of requests
    /// to a host the secret declares. Placeholders sent anywhere else are left as they are.
    pub(crate) fn rewrite(
        request: &mut http::Request<polymer_deno::ReqBody>,
    ) -> Result<(), JsErrorBox> {
        let state = Self::global();
        let loopback = matches!(
            request.uri().host(),
            Some("localhost" | "127.0.0.1" | "[::1]")
        );
        if request.uri().scheme_str() != Some("https") && !loopback {
            return Ok(());
        }
        let invalid = || JsErrorBox::type_error("invalid request URL after secret substitution");
        let host = request
            .uri()
            .authority()
            .map(|authority| {
                authority
                    .as_str()
                    .rsplit('@')
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            })
            .unwrap_or_default();
        let path = request
            .uri()
            .path_and_query()
            .map(|path| path.as_str().to_owned())
            .unwrap_or_default();
        if let Some(rewritten) = state.substitute(&path, &host, true) {
            let mut parts = request.uri().clone().into_parts();
            parts.path_and_query = Some(rewritten.parse().map_err(|_| invalid())?);
            *request.uri_mut() = http::Uri::from_parts(parts).map_err(|_| invalid())?;
        }
        for value in request.headers_mut().values_mut() {
            let Some(rewritten) = value
                .to_str()
                .ok()
                .and_then(|text| state.substitute(text, &host, false))
            else {
                continue;
            };
            *value = http::HeaderValue::from_str(&rewritten)
                .map_err(|_| JsErrorBox::type_error("a secret is not a valid header value"))?;
        }
        Ok(())
    }

    fn substitute(&self, text: &str, host: &str, encode: bool) -> Option<String> {
        if !text.contains(PREFIX) {
            return None;
        }
        let now = Instant::now();
        let mut output = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find(PREFIX) {
            output.push_str(&rest[..start]);
            let token = rest.get(start..start + TOKEN).unwrap_or(&rest[start..]);
            match self
                .placeholders
                .get(token)
                .filter(|placeholder| placeholder.expires > now && placeholder.allows(host))
            {
                Some(placeholder) if encode => {
                    output.extend(percent_encoding::utf8_percent_encode(
                        &placeholder.value.reveal(),
                        percent_encoding::NON_ALPHANUMERIC,
                    ))
                }
                Some(placeholder) => output.push_str(&placeholder.value.reveal()),
                None => output.push_str(token),
            }
            rest = &rest[start + token.len()..];
        }
        output.push_str(rest);
        Some(output)
    }

    /// Replaces the values of secrets declared for `host` in a response body with their
    /// placeholders, so they never reach JavaScript.
    pub(crate) fn scrub(&self, host: &str, mut text: String) -> String {
        for entry in &self.placeholders {
            if !entry.allows(host) {
                continue;
            }
            let value = entry.value.reveal();
            if value.is_empty() {
                continue;
            }
            let encoded = Zeroizing::new(
                percent_encoding::utf8_percent_encode(&value, percent_encoding::NON_ALPHANUMERIC)
                    .to_string(),
            );
            for form in [value.as_str(), encoded.as_str()] {
                if text.contains(form) {
                    text = text.replace(form, entry.key());
                }
            }
        }
        text
    }
}
