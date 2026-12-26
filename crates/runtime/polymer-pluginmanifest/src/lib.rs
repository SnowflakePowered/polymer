//! Plugin manifests (`plugin.toml`): parsing and validation, independent of the runtime that
//! executes plugins.

mod config;
mod credentials;
mod emulator;
mod id;
mod manifest;
mod migration;
mod permission;
mod platform;
mod scraper;
mod secrets;
mod service;
mod source;
mod theme;

pub use config::{PluginChoice, PluginConfig, PluginConfigError, PluginOption};
pub use credentials::{CredentialDeclaration, CredentialUses};
pub use emulator::{EmulatorBlock, SaveStateConfig};
pub use id::PluginId;
pub use manifest::{
    AnyPluginManifest, PackageError, PluginCache, PluginClass, PluginManifest, PluginMeta,
    PluginTargets,
};
pub use migration::MigrationBlock;
pub use permission::PluginPermission;
pub use platform::PlatformBlock;
pub use scraper::{ScrapeRequirement, ScraperBlock};
pub use secrets::SecretDeclaration;
pub use service::{ServiceBlock, ServiceEventName};
pub use source::{PackageArchive, PackageEntry, PackageSource};
pub use theme::{DebugBar, ThemeBlock, ThemeDebug};
