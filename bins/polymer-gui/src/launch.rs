use polymer_controllers::ControllerTopology;
pub use polymer_runtime::Hooks;
use std::collections::HashSet;

// Native game-host launch contracts and their shell adapters.

/// Launch plan accepted only after the shell DOM has resolved every
/// plugin surface selector to a live tracked-surface node.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachedLaunchPlan {
    pub command: String,
    #[serde(default)]
    pub working_directory: Option<String>,
    #[serde(default)]
    pub env: Vec<(String, String)>,
    #[serde(default)]
    pub arguments: Vec<String>,
    #[serde(default)]
    pub isolated: bool,
    #[serde(default)]
    pub intent: Option<polymer_runtime::AndroidIntent>,
    #[serde(default)]
    pub adopt_package_id: bool,
    #[serde(default)]
    pub bypass_license_check: bool,
    pub hooks: Hooks,
    #[serde(default)]
    pub surfaces: Vec<AttachedTrackedSurface>,
    #[serde(default)]
    pub controller_topology: ControllerTopology,
    pub machine: String,
    #[serde(default)]
    pub launchable: Option<String>,
    #[serde(default)]
    pub prepared_filesystem: Option<String>,
    #[serde(default)]
    pub controller_session: Option<String>,
    #[serde(default)]
    pub launch_set: Vec<serde_json::Value>,
    #[serde(default)]
    pub initial_disc_index: u32,
    #[serde(default)]
    pub can_change_disc: bool,
    #[serde(default)]
    pub save_states: Option<polymer_pluginhost::emulator::SaveStateConfig>,
    #[serde(default)]
    pub quick_resume_cache: Option<QuickResumeCache>,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct QuickResumeCache {
    pub key: String,
    pub emulator: String,
    pub revision: String,
    #[serde(default)]
    pub disc_index: u32,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachedTrackedSurface {
    pub index: u32,
    #[serde(default)]
    pub rotation: i32,
    pub selector: Option<String>,
    /// Blitz node ID validated by the shell DOM at attachment time.
    #[serde(deserialize_with = "AttachedTrackedSurface::deserialize_attach")]
    pub attach: usize,
    /// `<tracked-surface-group>` resolved by the shell DOM at attachment time.
    #[serde(skip)]
    pub group: Option<u64>,
}

impl AttachedTrackedSurface {
    fn deserialize_attach<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<usize, D::Error> {
        let value = <f64 as serde::Deserialize>::deserialize(deserializer)?;
        if value.fract() != 0.0 || !(0.0..=9_007_199_254_740_991.0).contains(&value) {
            return Err(serde::de::Error::custom(format!(
                "surface attachment {value} is not a safe integer"
            )));
        }
        Ok(value as usize)
    }
}

impl AttachedLaunchPlan {
    pub fn validate(&self) -> Result<(), String> {
        if self.command.trim().is_empty() {
            return Err("command must not be empty".to_owned());
        }
        if self.hooks.graphics.is_empty() {
            return Err("at least one graphics hook is required".to_owned());
        }
        if self.hooks.graphics.iter().collect::<HashSet<_>>().len() != self.hooks.graphics.len() {
            return Err("graphics hooks must be unique".to_owned());
        }
        if self.hooks.input.iter().collect::<HashSet<_>>().len() != self.hooks.input.len() {
            return Err("input hooks must be unique".to_owned());
        }
        if self.surfaces.is_empty() || self.surfaces.len() > 16 {
            return Err("surfaces must contain 1..=16 entries".to_owned());
        }
        let mut indices = HashSet::new();
        for surface in &self.surfaces {
            if surface.index >= 16 || !indices.insert(surface.index) {
                return Err(format!(
                    "surface index {} is outside 0..=15 or duplicated",
                    surface.index
                ));
            }
            if let Some(selector) = &surface.selector {
                regex::Regex::new(selector)
                    .map_err(|error| format!("invalid surface selector '{selector}': {error}"))?;
            }
        }
        polymer_runtime::RenderConfiguration {
            surfaces: self
                .surfaces
                .iter()
                .map(|surface| polymer_runtime::SurfaceRequest {
                    index: surface.index,
                    pattern: surface.selector.clone(),
                    rotation: surface.rotation,
                })
                .collect(),
        }
        .validate()?;
        self.controller_topology
            .validate_for_machine(&self.machine)?;
        Ok(())
    }
}
