use serde::{Deserialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
use thiserror::Error;

use crate::{
    CredentialDeclaration, CredentialUses, EmulatorBlock, MigrationBlock, PackageSource,
    PlatformBlock, PluginConfig, ScraperBlock, SecretDeclaration, ServiceBlock, ThemeBlock,
};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(transparent)]
pub struct PluginTargets(Option<Vec<String>>);

impl PluginTargets {
    pub fn supports(&self, target: &str) -> bool {
        self.0
            .as_ref()
            .is_none_or(|targets| targets.iter().any(|item| item == target))
    }
}

/// Keys owned by the generic `[plugin]` block.
#[derive(Debug, Deserialize)]
struct PluginBlock {
    id: String,
    version: String,
    class: String,
    main: PathBuf,
    api: semver::VersionReq,
    #[serde(default)]
    caches: Vec<PluginCache>,
    #[serde(default)]
    permissions: PluginPermissions,
    #[serde(default)]
    config: PluginConfig,
    #[serde(default)]
    meta: PluginMeta,
    #[serde(default)]
    credentials: CredentialUses,
    #[serde(default)]
    secrets: BTreeMap<String, SecretDeclaration>,
    #[serde(default)]
    android: AndroidBlock,
}

/// Keys owned by the `[plugin.android]` block.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub(crate) struct AndroidBlock {
    /// Whether an Android host answers requests for its own package's signing certificates with the
    /// plugin's, for emulators that verify their signature before their identity is adopted.
    #[serde(default)]
    pub(crate) adopt_package_id: bool,
    /// Whether an Android host keeps the emulator's Google Play licence check from running, for
    /// emulators whose licence check cannot pass in a process that does not own their package.
    #[serde(default)]
    pub(crate) bypass_license_check: bool,
}

/// Human-facing description of a package from `[plugin.meta]`.
#[derive(Debug, Default, Clone, Deserialize, Eq, PartialEq)]
pub struct PluginMeta {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// An image in the package.
    #[serde(default)]
    pub icon: Option<PathBuf>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct PluginPermissions {
    #[serde(default)]
    pub(crate) net: NetworkPermissions,
    #[serde(default)]
    pub(crate) ipc: IpcPermissions,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct IpcPermissions {
    /// Glob patterns of the local pipe names the plugin may connect to through `polymer:ipc`.
    #[serde(default)]
    pub(crate) pipes: Vec<String>,
}

impl IpcPermissions {
    fn validate(&self) -> Result<(), PackageError> {
        match self.pipes.iter().find(|pipe| {
            glob::Pattern::new(pipe).is_err()
                || pipe.split('/').any(|segment| {
                    segment.is_empty()
                        || segment == "."
                        || segment == ".."
                        || segment.contains(['\\', ':'])
                })
        }) {
            Some(pipe) => Err(PackageError::InvalidIpcPipe(pipe.clone())),
            None => Ok(()),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) struct NetworkPermissions {
    #[serde(default)]
    pub(crate) allowed_hosts: Vec<String>,
    /// Allowed hosts whose certificates are not verified, for hosts whose certificates
    /// cannot be, such as chains signed with SHA-1 or certificates without a
    /// subjectAltName. Requests to them can be intercepted.
    #[serde(default)]
    pub(crate) insecure_hosts: Vec<String>,
}

impl NetworkPermissions {
    fn validate(&self) -> Result<(), PackageError> {
        match self
            .insecure_hosts
            .iter()
            .find(|host| !self.allowed_hosts.contains(host))
        {
            Some(host) => Err(PackageError::InsecureHost(host.clone())),
            None => Ok(()),
        }
    }
}

/// Persistent, plugin-local cache storage declared by a package.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct PluginCache {
    /// Stable key used by the plugin when requesting the cache resource.
    pub key: String,
    /// Human-readable name suitable for cache-management UI.
    pub label: String,
}

impl PluginCache {
    fn validate_all(caches: &[Self]) -> Result<(), PackageError> {
        let mut keys = BTreeSet::new();
        for cache in caches {
            if cache.key.is_empty()
                || !cache
                    .key
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            {
                return Err(PackageError::InvalidCacheKey(cache.key.clone()));
            }
            if cache.label.trim().is_empty() {
                return Err(PackageError::InvalidCacheLabel(cache.key.clone()));
            }
            if !keys.insert(cache.key.clone()) {
                return Err(PackageError::DuplicateCache(cache.key.clone()));
            }
        }
        Ok(())
    }
}

/// A validated `plugin.toml`. `B` is the block belonging to the plugin class, such as
/// `[emulator]`.
pub struct PluginManifest<B> {
    source: PackageSource,
    main: String,
    plugin: PluginBlock,
    block: B,
    credentials: Vec<CredentialDeclaration>,
    document: serde_json::Value,
}

pub trait PluginClass: DeserializeOwned + Send + Sync + Sized + 'static {
    const CLASS: &'static str;
    const BLOCK_REQUIRED: bool = true;

    fn prepare(manifest: &mut PluginManifest<Self>) -> Result<(), PackageError>;

    /// The Android packages, in order of preference, whose installed copy the plugin may run.
    fn android_packages(&self) -> &[String] {
        &[]
    }
}

impl<B: PluginClass> PluginManifest<B> {
    /// Reads and validates the package's `plugin.toml`.
    pub fn load(source: PackageSource) -> Result<Self, PackageError> {
        let table = source
            .read_to_string("plugin.toml")?
            .parse::<toml::Table>()?;
        Self::from_table(source, table)
    }

    fn from_table(source: PackageSource, mut table: toml::Table) -> Result<Self, PackageError> {
        let document = serde_json::to_value(&table).expect("TOML tables are JSON-compatible");
        let plugin: PluginBlock = table
            .remove("plugin")
            .ok_or_else(|| PackageError::MissingBlock("plugin".to_owned()))?
            .try_into()?;
        crate::PluginId::parse(&plugin.id)?;
        if plugin.class != B::CLASS {
            return Err(PackageError::UnexpectedClass {
                expected: B::CLASS,
                actual: plugin.class,
            });
        }
        PluginCache::validate_all(&plugin.caches)?;
        plugin.config.validate()?;
        plugin.permissions.net.validate()?;
        for (id, secret) in &plugin.secrets {
            secret.validate(
                id,
                &plugin.permissions.net.allowed_hosts,
                &plugin.permissions.net.insecure_hosts,
            )?;
        }
        plugin.permissions.ipc.validate()?;
        plugin
            .meta
            .icon
            .as_deref()
            .map(PackageSource::relative)
            .transpose()?;
        let main = PackageSource::relative(&plugin.main)
            .map_err(|_| PackageError::InvalidPluginMain(plugin.main.clone()))?;
        let block: B = match table.remove(B::CLASS) {
            Some(block) => block.try_into()?,
            None if !B::BLOCK_REQUIRED => toml::Table::new().try_into()?,
            None => return Err(PackageError::MissingBlock(B::CLASS.to_owned())),
        };
        let mut credentials: Vec<CredentialDeclaration> = table
            .remove("credentials")
            .map(toml::Value::try_into)
            .transpose()?
            .unwrap_or_default();
        CredentialDeclaration::prepare_all(&mut credentials, &source)?;
        let mut manifest = Self {
            source,
            main,
            plugin,
            block,
            credentials,
            document,
        };
        B::prepare(&mut manifest)?;
        Ok(manifest)
    }
}

impl<B> PluginManifest<B> {
    /// The directory or archive holding `plugin.toml`.
    pub fn source(&self) -> &PackageSource {
        &self.source
    }

    /// The package-relative, `/`-separated path of the entry point.
    pub fn main(&self) -> &str {
        &self.main
    }

    pub fn block(&self) -> &B {
        &self.block
    }

    pub(crate) fn block_mut(&mut self) -> &mut B {
        &mut self.block
    }

    pub fn id(&self) -> &str {
        &self.plugin.id
    }

    pub fn version(&self) -> &str {
        &self.plugin.version
    }

    pub fn class(&self) -> &str {
        &self.plugin.class
    }

    pub fn api(&self) -> &semver::VersionReq {
        &self.plugin.api
    }

    pub fn caches(&self) -> &[PluginCache] {
        &self.plugin.caches
    }

    pub fn meta(&self) -> &PluginMeta {
        &self.plugin.meta
    }

    pub fn config(&self) -> &PluginConfig {
        &self.plugin.config
    }

    pub fn allowed_hosts(&self) -> &[String] {
        &self.plugin.permissions.net.allowed_hosts
    }

    pub fn insecure_hosts(&self) -> &[String] {
        &self.plugin.permissions.net.insecure_hosts
    }

    pub fn adopt_package_id(&self) -> bool {
        self.plugin.android.adopt_package_id
    }

    pub fn bypass_license_check(&self) -> bool {
        self.plugin.android.bypass_license_check
    }

    /// Glob patterns of the local pipes the plugin may connect to.
    pub fn ipc_pipes(&self) -> &[String] {
        &self.plugin.permissions.ipc.pipes
    }

    /// The credentials the plugin declares with `[[credentials]]`.
    pub fn credentials(&self) -> &[CredentialDeclaration] {
        &self.credentials
    }

    /// The secrets the plugin receives from keyservers, from `[plugin.secrets]`.
    pub fn secrets(&self) -> &BTreeMap<String, SecretDeclaration> {
        &self.plugin.secrets
    }

    /// The credential IDs the plugin reads, from `[plugin.credentials].uses`.
    pub fn credential_uses(&self) -> &[String] {
        &self.plugin.credentials.uses
    }

    /// The whole `plugin.toml`.
    pub fn document(&self) -> &serde_json::Value {
        &self.document
    }
}

/// A manifest of whichever class its `plugin.toml` declares.
pub enum AnyPluginManifest {
    Emulator(PluginManifest<EmulatorBlock>),
    Migration(PluginManifest<MigrationBlock>),
    Platform(PluginManifest<PlatformBlock>),
    Scraper(PluginManifest<ScraperBlock>),
    Service(PluginManifest<ServiceBlock>),
    Theme(PluginManifest<ThemeBlock>),
}

impl AnyPluginManifest {
    /// Reads and validates the package's `plugin.toml` as the class it declares.
    pub fn load(source: PackageSource) -> Result<Self, PackageError> {
        Self::load_for_target(source, None)
    }

    pub fn load_for_target(
        source: PackageSource,
        target: Option<&str>,
    ) -> Result<Self, PackageError> {
        #[derive(Deserialize)]
        struct Header {
            plugin: HeaderPlugin,
        }
        #[derive(Deserialize)]
        struct HeaderPlugin {
            class: String,
            #[serde(default)]
            targets: PluginTargets,
        }
        let text = source.read_to_string("plugin.toml")?;
        let table = text.parse::<toml::Table>()?;
        let header: Header = match table.clone().try_into() {
            Ok(header) => header,
            Err(error) => {
                return Err(toml::from_str::<Header>(&text)
                    .err()
                    .unwrap_or(error)
                    .into());
            }
        };
        if let Some(target) = target
            && !header.plugin.targets.supports(target)
        {
            return Err(PackageError::UnsupportedTarget(target.to_owned()));
        }
        Ok(match header.plugin.class.as_str() {
            EmulatorBlock::CLASS => Self::Emulator(PluginManifest::from_table(source, table)?),
            MigrationBlock::CLASS => Self::Migration(PluginManifest::from_table(source, table)?),
            PlatformBlock::CLASS => Self::Platform(PluginManifest::from_table(source, table)?),
            ScraperBlock::CLASS => Self::Scraper(PluginManifest::from_table(source, table)?),
            ServiceBlock::CLASS => Self::Service(PluginManifest::from_table(source, table)?),
            ThemeBlock::CLASS => Self::Theme(PluginManifest::from_table(source, table)?),
            class => return Err(PackageError::UnknownClass(class.to_owned())),
        })
    }

    fn common(&self) -> &PluginBlock {
        match self {
            Self::Emulator(manifest) => &manifest.plugin,
            Self::Migration(manifest) => &manifest.plugin,
            Self::Platform(manifest) => &manifest.plugin,
            Self::Scraper(manifest) => &manifest.plugin,
            Self::Service(manifest) => &manifest.plugin,
            Self::Theme(manifest) => &manifest.plugin,
        }
    }

    pub fn id(&self) -> &str {
        &self.common().id
    }

    pub fn class(&self) -> &str {
        &self.common().class
    }

    pub fn version(&self) -> &str {
        &self.common().version
    }

    pub fn api(&self) -> &semver::VersionReq {
        &self.common().api
    }

    pub fn meta(&self) -> &PluginMeta {
        &self.common().meta
    }
}

#[derive(Debug, Error)]
pub enum PackageError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Manifest(#[from] toml::de::Error),
    #[error(transparent)]
    GlobPattern(#[from] glob::PatternError),
    #[error(transparent)]
    Glob(#[from] glob::GlobError),
    #[error(transparent)]
    Configuration(#[from] polymer_config::error::Error),
    #[error("package path is not UTF-8: {}", .0.display())]
    NonUtf8Path(PathBuf),
    #[error("configuration definition pattern matched no files: {0}")]
    EmptyDefinitionPattern(String),
    #[error("{}: {message}", dunce::simplified(path).display())]
    Archive { path: PathBuf, message: String },
    #[error("{}: {source}", dunce::simplified(path).display())]
    Unreadable {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("package path escapes its root: {}", .0.display())]
    EscapesPackage(PathBuf),
    #[error("insecure host '{0}' is not an allowed host")]
    InsecureHost(String),
    #[error("IPC pipe '{0}' must be a glob of plain relative name segments")]
    InvalidIpcPipe(String),
    #[error("emulator package has no input definition")]
    NoInputDefinition,
    #[error("emulator package does not support platform '{0}'")]
    UnknownPlatform(String),
    #[error("invalid plugin ID '{0}'")]
    InvalidPluginId(String),
    #[error("plugin manifest has no [{0}] block")]
    MissingBlock(String),
    #[error("plugin class '{0}' is not known")]
    UnknownClass(String),
    #[error("plugin does not support host '{0}'")]
    UnsupportedTarget(String),
    #[error("plugin class '{actual}' does not match expected class '{expected}'")]
    UnexpectedClass {
        expected: &'static str,
        actual: String,
    },
    #[error("plugin module specifier: {0}")]
    ModuleSpecifier(String),
    #[error("invalid plugin cache key '{0}'")]
    InvalidCacheKey(String),
    #[error("plugin cache '{0}' must have a non-empty label")]
    InvalidCacheLabel(String),
    #[error("duplicate plugin cache '{0}'")]
    DuplicateCache(String),
    #[error("plugin config option '{0}' needs a display name and a default among its choices")]
    InvalidConfigOption(String),
    #[error("duplicate credential '{0}'")]
    DuplicateCredential(String),
    #[error("credential '{id}': {reason}")]
    InvalidCredential { id: String, reason: String },
    #[error("secret '{id}': {reason}")]
    InvalidSecret { id: String, reason: String },
    #[error("invalid namespaced scrape key '{0}'")]
    InvalidScrapeKey(String),
    #[error("duplicate scraper provides key '{0}'")]
    DuplicateScrapeKey(String),
    #[error("invalid scraper requirement '{0}'")]
    InvalidScrapeRequirement(String),
    #[error("emulator save-state revision must not be empty")]
    InvalidSaveStateRevision,
    #[error("plugin main must be a confined package-relative path: {}", .0.display())]
    InvalidPluginMain(PathBuf),
    #[error("theme debug serve command must not be empty")]
    InvalidThemeServe,
    #[error("theme debug URL must be an absolute HTTP(S) URL: {0}")]
    InvalidThemeDebugUrl(String),
    #[error(
        "layout '{layout}' does not identify one next port on '{console}' (candidates: {candidates:?})"
    )]
    AmbiguousLayout {
        console: String,
        layout: String,
        candidates: Vec<String>,
    },
}
