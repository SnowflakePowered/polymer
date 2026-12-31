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
    GameCatalog, GameCatalogError, ImportOrigin, LibrarySource, MigrationEntry, MountedTitleRow, AddonSource, PackageAddon,
    PLAY_COUNT, PLAY_LAST, PLAY_TIME, PlayEvent,
};
pub use discs::{DiscSets, Serial};
pub use model::{
    Game, GamePage, GameQuery, GameSort, IdentifiedLaunchable, Launchable, MediaData,
    MediaResource, Metadata, MetadataData, MetadataInput, MetadataInputData, MetadataValue,
    RetroAchievementsGame,
};
