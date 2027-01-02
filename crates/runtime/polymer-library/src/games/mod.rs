mod catalog;
mod discs;
mod manifest;
mod model;
mod preview;
pub use manifest::{CuePart, CueTemplate, PackageFile, PackageManifest};
pub use preview::MediaPreview;
mod schema;
mod uri;
pub use uri::{
    InstalledArtifact, InstalledLocation, LaunchableUri, MountedTitle, ResolvedLaunchable,
};

pub use catalog::{
    AddonSource, GameCatalog, GameCatalogError, ImportOrigin, LibrarySource, MigrationEntry,
    MountedTitleRow, PLAY_COUNT, PLAY_LAST, PLAY_TIME, PackageAddon, PlayEvent,
};
pub use catalog::{
    ModBinding, ModCommand, ModFormat, PackRoot, PackView, StoredPatch, VariantDisc, VariantInfo,
};
pub use discs::{DiscSets, Serial};
pub use model::{
    Game, GamePage, GameQuery, GameSort, IdentifiedLaunchable, Launchable, MediaData,
    MediaResource, Metadata, MetadataData, MetadataInput, MetadataInputData, MetadataValue,
    RetroAchievementsGame,
};
