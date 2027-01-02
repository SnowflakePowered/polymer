use polymer_config::{ConfigurationToml, ast::ConfigurationDefinition};
use serde::Deserialize;
use std::{path::PathBuf, sync::Arc};
use toml_spanner::Arena;

use crate::{PackageError, PackageSource, PluginClass, PluginManifest};

/// Keys owned directly by the `[emulator]` block.
#[derive(Deserialize)]
pub struct EmulatorBlock {
    platforms: Vec<String>,
    configuration: ConfigurationBlock,
    #[serde(default, rename = "mod-formats")]
    mod_formats: Vec<PathBuf>,
    #[serde(default, rename = "console-mods")]
    console_mods: Vec<String>,
    #[serde(default)]
    savestates: Option<SaveStateConfig>,
    #[serde(default)]
    android: AndroidBlock,
    #[serde(skip)]
    definition: Option<Arc<ConfigurationDefinition>>,
}

#[derive(Clone, Debug, Deserialize, serde::Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SaveStateConfig {
    #[serde(default)]
    pub max: Option<std::num::NonZeroU32>,
    #[serde(default)]
    pub revision: Option<String>,
}

/// Keys owned by the `[emulator.android]` block.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct AndroidBlock {
    /// Package names of the emulator's Android builds, such as the store and preview builds.
    #[serde(default)]
    packages: Vec<String>,
}

/// Keys owned by the `[emulator.configuration]` block.
#[derive(Debug, Deserialize)]
struct ConfigurationBlock {
    definitions: Vec<PathBuf>,
    #[serde(default, rename = "default-input-target")]
    default_input_target: Option<String>,
}

impl ConfigurationBlock {
    fn add_default_ports(
        &self,
        definition: &mut ConfigurationDefinition,
    ) -> Result<(), PackageError> {
        use polymer_config::ast::{LayoutDefinition, OwnedTargetPath, PortDefinition};
        let Some(target) = &self.default_input_target else {
            return Ok(());
        };
        let input = definition
            .input
            .as_mut()
            .ok_or(PackageError::NoInputDefinition)?;
        let target = OwnedTargetPath::new(target.as_str())?;
        for machine in consolespec::MachineSpec::all() {
            if input.platforms.contains_key(machine.id()) {
                continue;
            }
            let mut ports = polymer_config::ast::PlatformDefinition::new();
            for group in machine
                .input_groups()
                .filter(|g| g.ports() > 0 && g.inputs().len() > 0)
            {
                let layouts: Box<[Box<str>]> = group.inputs().map(Into::into).collect();
                for layout in &layouts {
                    input
                        .layouts
                        .entry(layout.clone())
                        .or_insert_with(|| LayoutDefinition {
                            mapping: Default::default(),
                            options: Box::default(),
                        });
                }
                ports.insert(
                    group.name().into(),
                    (0..usize::from(group.ports()))
                        .map(|index| PortDefinition {
                            index,
                            target: target.clone(),
                            layouts: layouts.clone(),
                            emit: Default::default(),
                        })
                        .collect(),
                );
            }
            input.platforms.insert(machine.id().into(), ports);
        }
        Ok(())
    }
}

impl PluginClass for EmulatorBlock {
    const CLASS: &'static str = "emulator";

    fn android_packages(&self) -> &[String] {
        &self.android.packages
    }

    fn prepare(manifest: &mut PluginManifest<Self>) -> Result<(), PackageError> {
        manifest.source().require_file(manifest.main())?;
        let emulator = manifest.block();
        if emulator
            .savestates
            .as_ref()
            .and_then(|states| states.revision.as_deref())
            .is_some_and(|revision| revision.trim().is_empty())
        {
            return Err(PackageError::InvalidSaveStateRevision);
        }
        let mut sources = Vec::new();
        for pattern in &emulator.configuration.definitions {
            let pattern = PackageSource::relative(pattern)?;
            let matches = manifest.source().matching(&pattern)?;
            if matches.is_empty() {
                return Err(PackageError::EmptyDefinitionPattern(pattern));
            }
            for path in matches {
                sources.push(manifest.source().read_to_string(&path)?);
            }
        }
        let arena = Arena::new();
        let parsed = ConfigurationToml::try_from_tomls(&arena, sources.iter().map(String::as_str))?;
        let mut definition = ConfigurationDefinition::from(parsed);
        emulator.configuration.add_default_ports(&mut definition)?;
        let mut formats = Vec::new();
        for pattern in &emulator.mod_formats {
            let pattern = PackageSource::relative(pattern)?;
            let matches = manifest.source().matching(&pattern)?;
            if matches.is_empty() {
                return Err(PackageError::EmptyDefinitionPattern(pattern));
            }
            for path in matches {
                let text = manifest.source().read_to_string(&path)?;
                formats.push(text.parse::<toml::Table>()?);
            }
        }
        let console = serde_json::json!(emulator.console_mods);
        manifest.document["emulator"]["mod-formats"] = serde_json::json!(formats);
        manifest.document["emulator"]["console-mods"] = console;
        manifest.block_mut().definition = Some(Arc::new(definition));
        Ok(())
    }
}

impl PluginManifest<EmulatorBlock> {
    /// The emulator's configuration definition, parsed from its definition files.
    pub fn definition(&self) -> &Arc<ConfigurationDefinition> {
        self.block()
            .definition
            .as_ref()
            .expect("emulator manifest was prepared during loading")
    }

    pub fn platforms(&self) -> &[String] {
        &self.block().platforms
    }

    pub fn save_states(&self) -> Option<&SaveStateConfig> {
        self.block().savestates.as_ref()
    }
}
