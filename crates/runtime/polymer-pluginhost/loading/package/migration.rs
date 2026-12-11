use super::plugin::PluginPackage;
use polymer_pluginmanifest::MigrationBlock;

pub type MigrationPlugin = PluginPackage<MigrationBlock>;
