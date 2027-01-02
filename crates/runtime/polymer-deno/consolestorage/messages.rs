pub use polymer_library::{ArtifactSummary as StorageArtifact, StorageInspection};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct StorageError(pub String);

impl From<String> for StorageError {
    fn from(error: String) -> Self {
        Self(error)
    }
}

impl From<&str> for StorageError {
    fn from(error: &str) -> Self {
        Self(error.to_owned())
    }
}

impl StorageError {
    pub fn from_display(error: impl std::fmt::Display) -> Self {
        Self(error.to_string())
    }
}

#[derive(Debug, Serialize)]
pub struct StoragePlatform {
    pub platform: String,
    pub plugin: String,
    /// Whether the platform plugin checks for and fetches title updates.
    pub updates: bool,
}

#[derive(Debug, Serialize)]
pub struct StorageRemovalPlan {
    pub requested: Vec<String>,
    pub affected: Vec<String>,
    pub revision: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageSave {
    pub id: String,
    pub title: String,
    pub description: String,
    pub modified: String,
    pub icon: Option<String>,
    pub byte_length: u64,
    pub blocks: Option<u64>,
    pub versions: usize,
}

#[derive(Debug, Serialize)]
pub struct StorageSaveCommit {
    pub id: String,
    pub parent: Option<String>,
    pub timestamp: String,
    pub operation: &'static str,
    pub screenshot: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct VolumeRef {
    pub kind: String,
    pub platform: String,
    pub id: String,
}

#[derive(Debug, Serialize)]
pub struct StorageVolume {
    pub kind: String,
    pub id: String,
    pub platform: String,
    pub label: Option<String>,
    pub keyed: bool,
    pub default_device: Option<String>,
    pub battery_profile: Option<String>,
    pub created: String,
    pub path: String,
}

service_messages! {
    /// Typed storage endpoints exposed to Deno without depending on the backend.
    pub struct ConsoleStorage(StorageError) {
        platforms: Platforms -> Vec<StoragePlatform>,
        inspect: Inspect { platform: String, id: String } -> StorageInspection,
        recover: Recover { platform: String, id: String } -> StorageInspection,
        install: Install {
            platform: String,
            id: String,
            path: std::path::PathBuf,
        } -> StorageArtifact,
        bootstrap: Bootstrap { platform: String, id: String, settings: Value } -> StorageInspection,
        uninstall: Uninstall {
            platform: String,
            id: String,
            ids: Vec<String>,
            revision: String,
        } -> Vec<StorageArtifact>,
        plan_removal: PlanRemoval {
            platform: String,
            id: String,
            ids: Vec<String>,
        } -> StorageRemovalPlan,
        list: List -> Vec<StorageVolume>,
        supports: Supports { kind: String, platform: String } -> bool,
        create: Create { kind: String, platform: String, label: Option<String> } -> StorageVolume,
        delete: Delete { kind: String, platform: String, id: String } -> (),
        set_label: SetLabel {
            kind: String,
            platform: String,
            id: String,
            label: Option<String>,
        } -> StorageVolume,
        fork: Fork { volume: VolumeRef, label: Option<String> } -> StorageVolume,
        saves: ListSaves { volume: VolumeRef } -> Vec<StorageSave>,
        save_history: SaveHistory { volume: VolumeRef, save: String } -> Vec<StorageSaveCommit>,
        restore_save: RestoreSave {
            volume: VolumeRef,
            save: String,
            commit: String,
        } -> StorageSaveCommit,
        copy_save: CopySave {
            volume: VolumeRef,
            save: String,
            destination: VolumeRef,
        } -> StorageSaveCommit,
        delete_save: DeleteSave { volume: VolumeRef, save: String } -> (),
    }
}
