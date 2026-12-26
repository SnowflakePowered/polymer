pub(crate) mod adapter;
pub(crate) mod js;

use crate::{loading::PackageError, plugin::PluginInstance};
use polymer_config::ast::{ConfigurationDefinition, ConfigurationInstance, PortAssignments};
use serde_json::Value;
use std::sync::Arc;
use thiserror::Error;

/// Fully realized arguments returned by an emulator plugin. Pluginhost owns
/// this contract, while the viewer decides how to install and launch it.
#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorLaunchArguments {
    pub command: String,
    #[serde(default)]
    pub working_directory: Option<String>,
    #[serde(default)]
    pub env: Vec<(String, String)>,
    #[serde(default)]
    pub argv: Vec<String>,
    #[serde(default)]
    pub isolate: bool,
    /// On Android, the activity in `command`'s APK that starts the emulator.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<polymer_protocol::AndroidIntent>,
    /// From `[plugin.android] adopt-package-id`; Android guests ignore it otherwise.
    #[serde(default, skip_deserializing)]
    pub adopt_package_id: bool,
    /// From `[plugin.android] bypass-license-check`; Android guests ignore it otherwise.
    #[serde(default, skip_deserializing)]
    pub bypass_license_check: bool,
    pub hooks: Hooks,
    #[serde(default)]
    pub surfaces: Vec<TrackedSurface>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub prepared_filesystem: Option<String>,
    #[serde(skip)]
    pub filesystem: Option<polymer_vfs::PreparedFilesystemLaunch>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub controller_session: Option<String>,
    #[serde(skip)]
    pub session: Option<crate::controller::ControllerSession>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controller_topology: Option<polymer_controllers::ControllerTopology>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub save_states: Option<SaveStateConfig>,
    #[serde(default, skip_deserializing)]
    pub quick_resume_accepted: bool,
    #[serde(default, skip_deserializing)]
    pub can_change_disc: bool,
    #[serde(default, skip_deserializing)]
    pub initial_disc_index: u32,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub quick_resume_screenshot: Option<Vec<u8>>,
}

impl EmulatorLaunchArguments {
    pub fn validate_render_configuration(&self) -> Result<(), String> {
        use polymer_protocol::{RenderConfiguration, SurfaceRequest};
        RenderConfiguration {
            surfaces: self
                .surfaces
                .iter()
                .map(|surface| SurfaceRequest {
                    index: surface.index,
                    pattern: surface.pattern.clone(),
                    rotation: surface.rotation,
                })
                .collect(),
        }
        .validate()
    }
}

pub use polymer_protocol::{GraphicsHook, Hooks, InputHook};

/// The plugin-facing description of an emulator surface. Viewer-only state,
/// such as a Blitz attachment ID, is added downstream.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackedSurface {
    pub index: u32,
    #[serde(default)]
    pub rotation: i32,
    #[serde(default)]
    pub pattern: Option<String>,
}

pub struct EmulatorLaunchInvocation {
    pub plugin: Arc<dyn EmulatorPluginInstance>,
    pub arguments: Value,
    pub configuration: ConfigurationInstance,
    pub storage: crate::filesystem::StorageFactories,
    pub quick_resume: Option<QuickResumeData>,
    pub topology: polymer_controllers::ControllerTopology,
    pub explicit_default: bool,
}

#[derive(Clone, Debug)]
pub struct QuickResumeData {
    pub state: Vec<u8>,
    pub screenshot: Option<Vec<u8>>,
}

pub type EmulatorPort = polymer_controllers::ControllerPort;

/// Emulator capability projected from a registered [`PluginInstance`].
pub trait EmulatorPluginInstance: PluginInstance {
    fn configuration_definition(&self) -> &ConfigurationDefinition;
    fn platforms(&self) -> &[String];
    fn save_states(&self) -> Option<&SaveStateConfig>;
    fn ports(&self, console: &str) -> Result<Vec<EmulatorPort>, PackageError>;
    fn port_assignments(
        &self,
        console: &str,
        layouts: &[String],
    ) -> Result<PortAssignments, PackageError>;
    fn materialize(
        &self,
        console: &str,
        assignments: PortAssignments,
    ) -> Result<ConfigurationInstance, PackageError>;
}

#[derive(Debug, Error)]
pub enum EmulatorHostError {
    #[error("plugin runtime failed: {0}")]
    Runtime(String),
    #[error(transparent)]
    Configuration(#[from] crate::configuration::ConfigurationAccessError),
}

pub use crate::loading::package::SaveStateConfig;
