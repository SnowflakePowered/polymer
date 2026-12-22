use crate::{
    CredentialDeclaration, CredentialUses, SecretDeclaration, manifest::PluginPermissions,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Something a plugin asks for in its `plugin.toml`.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum PluginPermission {
    /// Sending requests to a host.
    Network(String),
    /// Sending requests to a host without verifying its certificate.
    InsecureNetwork(String),
    /// Connecting to local pipes whose names match a glob pattern.
    Pipe(String),
    /// Reading the user's login for a credential the plugin uses or declares.
    Credential(String),
    /// Asking the user to log in on a web origin, and sending requests to it as them.
    Login(String),
    /// Receiving secrets from a keyserver.
    KeyServer(String),
}

impl PluginPermission {
    /// The permissions a validated `plugin.toml` declares.
    pub fn declared(manifest: &serde_json::Value) -> BTreeSet<Self> {
        #[derive(Deserialize)]
        struct Manifest {
            plugin: Plugin,
            #[serde(default)]
            credentials: Vec<CredentialDeclaration>,
        }
        #[derive(Deserialize)]
        struct Plugin {
            #[serde(default)]
            permissions: PluginPermissions,
            #[serde(default)]
            credentials: CredentialUses,
            #[serde(default)]
            secrets: BTreeMap<String, SecretDeclaration>,
        }
        let Manifest {
            plugin,
            credentials,
        } = Manifest::deserialize(manifest)
            .expect("plugin manifests are validated when they are loaded");
        let net = plugin.permissions.net;
        let mut permissions = net
            .allowed_hosts
            .into_iter()
            .filter(|host| !net.insecure_hosts.contains(host))
            .map(Self::Network)
            .collect::<BTreeSet<_>>();
        permissions.extend(
            net.insecure_hosts
                .iter()
                .cloned()
                .map(Self::InsecureNetwork),
        );
        permissions.extend(plugin.permissions.ipc.pipes.into_iter().map(Self::Pipe));
        permissions.extend(plugin.credentials.uses.into_iter().map(Self::Credential));
        for credential in credentials {
            permissions.insert(Self::Credential(credential.id));
            permissions.extend(credential.origins.into_iter().map(Self::Login));
        }
        permissions.extend(
            plugin
                .secrets
                .into_values()
                .map(|secret| Self::KeyServer(secret.keyserver.to_string())),
        );
        permissions
    }

    fn phrase(&self) -> (&'static str, &str) {
        match self {
            Self::Network(host) => ("Connect to", host),
            Self::InsecureNetwork(host) => ("Connect without checking certificates to", host),
            Self::Pipe(pipe) => ("Communicate with other programs through", pipe),
            Self::Credential(credential) => ("Use your login for", credential),
            Self::Login(origin) => ("Ask you to log in on", origin),
            Self::KeyServer(keyserver) => ("Receive access keys from", keyserver),
        }
    }

    /// Describes sorted permissions to the user, one line per kind.
    pub fn describe(permissions: &[Self]) -> String {
        permissions
            .chunk_by(|left, right| left.phrase().0 == right.phrase().0)
            .map(|kind| {
                let values = kind.iter().map(|item| item.phrase().1).collect::<Vec<_>>();
                format!("\u{2022} {} {}", kind[0].phrase().0, values.join(", "))
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}
