//! Common public identity for loaded plugins.

use crate::loading::{PluginCache, PluginConfig, PluginModuleLoader};

pub use crate::host::HostApi;

/// Runtime-neutral identity and package services shared by every plugin class.
pub trait PluginInstance: Send + Sync + 'static {
    fn id(&self) -> &str;
    fn version(&self) -> &str;
    fn class(&self) -> &str;
    fn module_loader(&self) -> &PluginModuleLoader;
    fn entrypoint(&self) -> &deno_core::ModuleSpecifier;

    fn caches(&self) -> &[PluginCache] {
        &[]
    }

    fn config(&self) -> &PluginConfig;

    fn meta(&self) -> &polymer_pluginmanifest::PluginMeta;

    /// The host API versions the plugin supports.
    fn api(&self) -> &semver::VersionReq;

    /// The parsed `plugin.toml`.
    fn manifest(&self) -> &serde_json::Value;

    /// The credentials the plugin declares.
    fn credentials(&self) -> &[polymer_pluginmanifest::CredentialDeclaration] {
        &[]
    }

    /// The credential IDs the plugin reads through `polymer:credentials`.
    fn credential_uses(&self) -> &[String] {
        &[]
    }

    /// The Android packages, in order of preference, whose installed copy the plugin may run.
    fn android_packages(&self) -> &[String] {
        &[]
    }

    /// Whether an Android host answers requests for its own package's signing certificates with the plugin's.
    fn adopt_package_id(&self) -> bool {
        false
    }

    /// Whether an Android host keeps the plugin's Google Play licence check from running.
    fn bypass_license_check(&self) -> bool {
        false
    }

    /// Glob patterns of the local pipes the plugin may connect to through `polymer:ipc`.
    fn ipc_pipes(&self) -> &[String] {
        &[]
    }

    /// The secrets the plugin receives from keyservers through `polymer:secrets`.
    fn secrets(
        &self,
    ) -> &std::collections::BTreeMap<String, polymer_pluginmanifest::SecretDeclaration> {
        static NONE: std::collections::BTreeMap<String, polymer_pluginmanifest::SecretDeclaration> =
            std::collections::BTreeMap::new();
        &NONE
    }
}
