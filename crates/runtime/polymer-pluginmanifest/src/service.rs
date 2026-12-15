use serde::Deserialize;

use crate::{PackageError, PluginClass, PluginManifest};

/// Every event a launch publishes, named as service plugins subscribe to them.
const EVENTS: &[&str] = &[
    "launch.start",
    "launch.ready",
    "launch.closed",
    "launch.error",
    "launch.surfacesChanged",
    "launch.audioChanged",
    "launch.discchange",
    "launch.message",
    "launch.achievementsessionchange",
    "launch.achievement",
    "launch.quickresumeerror",
    "launch.suspend",
    "launch.controllerchangeerror",
    "launch.pauseresumeerror",
];

/// The optional `[service]` block of a plugin that provides exports, credentials, and
/// handlers for the host events it lists.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceBlock {
    #[serde(default)]
    events: Vec<ServiceEventName>,
}

/// A host event a service plugin can receive through `onEvent`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ServiceEventName(&'static str);

impl ServiceEventName {
    /// The event for a launch event as the frontend names it, such as `ready`.
    pub fn from_launch(name: &str) -> Option<Self> {
        EVENTS
            .iter()
            .find(|event| event.strip_prefix("launch.") == Some(name))
            .map(|event| Self(event))
    }

    pub fn as_str(self) -> &'static str {
        self.0
    }
}

impl serde::Serialize for ServiceEventName {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0)
    }
}

impl<'de> Deserialize<'de> for ServiceEventName {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        EVENTS
            .iter()
            .find(|event| **event == name)
            .map(|event| Self(event))
            .ok_or_else(|| serde::de::Error::custom(format!("unknown service event '{name}'")))
    }
}

impl PluginClass for ServiceBlock {
    const CLASS: &'static str = "service";
    const BLOCK_REQUIRED: bool = false;

    fn prepare(manifest: &mut PluginManifest<Self>) -> Result<(), PackageError> {
        manifest.source().require_file(manifest.main())
    }
}

impl PluginManifest<ServiceBlock> {
    /// The host events the plugin receives through `onEvent`.
    pub fn events(&self) -> &[ServiceEventName] {
        &self.block().events
    }
}
