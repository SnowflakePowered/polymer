use serde::Deserialize;

use crate::{PackageError, PluginClass, PluginManifest};

/// The optional `[migration]` block of a plugin that reads another frontend's library through
/// its `onDiscover` export.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MigrationBlock {}

impl PluginClass for MigrationBlock {
    const CLASS: &'static str = "migration";
    const BLOCK_REQUIRED: bool = false;

    fn prepare(manifest: &mut PluginManifest<Self>) -> Result<(), PackageError> {
        manifest.source().require_file(manifest.main())
    }
}
