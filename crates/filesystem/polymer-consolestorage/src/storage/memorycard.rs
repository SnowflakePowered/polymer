use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_bytes::ByteBuf;

use crate::savegame::SaveDepotId;
use crate::storage::validate_storage_path;
use crate::{EntryKind, Error, MountableStorage, Storage};

pub type Reconcile = Arc<dyn Fn(&[u8]) -> Result<(), Error> + Send + Sync>;

pub type FolderFiles = BTreeMap<String, ByteBuf>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playstation2FolderFile {
    pub name: String,
    #[serde(with = "serde_bytes", default)]
    pub dirent: Vec<u8>,
    #[serde(with = "serde_bytes")]
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playstation2FolderSave {
    pub name: String,
    #[serde(with = "serde_bytes", default)]
    pub dirent: Vec<u8>,
    pub files: Vec<Playstation2FolderFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameCubeFolderSave {
    pub name: String,
    #[serde(with = "serde_bytes")]
    pub gci: Vec<u8>,
}

/// A battery save's parts. Parts a codec leaves out keep their stored bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatteryFolderSave {
    pub name: String,
    pub parts: FolderFiles,
}

/// A save in the shape its platform's codecs exchange.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FolderSave {
    Playstation2(Playstation2FolderSave),
    GameCube(GameCubeFolderSave),
    Battery(BatteryFolderSave),
}

impl FolderSave {
    pub fn name(&self) -> &str {
        match self {
            Self::Playstation2(save) => &save.name,
            Self::GameCube(save) => &save.name,
            Self::Battery(save) => &save.name,
        }
    }

    /// Whether `entry` reads this save back. Battery layouts convert lossily, so any
    /// battery save of the same name does.
    pub(crate) fn reads_back(&self, entry: &FolderEntry) -> bool {
        entry.name == self.name()
            && match (self, &entry.save) {
                (Self::Battery(_), Some(Self::Battery(_))) => true,
                (save, Some(decoded)) => save == decoded,
                (_, None) => false,
            }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct FolderBuild {
    pub context: FolderFiles,
    pub saves: Vec<FolderSave>,
}

/// A save found in an emulator's folder, or only its name when it does not decode.
#[derive(Clone, Debug, Deserialize)]
pub struct FolderEntry {
    pub name: String,
    pub save: Option<FolderSave>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct FolderSplit {
    #[serde(default)]
    pub context: FolderFiles,
    pub entries: Vec<FolderEntry>,
}

/// Converts canonical saves to and from an emulator's folder layout.
pub trait FolderCodec: Send + Sync {
    fn build(&self, input: FolderBuild) -> Result<FolderFiles, Error>;

    /// `context` is the context `build` was given. `None` leaves every stored save untouched.
    fn split(&self, files: FolderFiles, context: FolderFiles)
    -> Result<Option<FolderSplit>, Error>;

    /// Whether renaming an entry to `name` deletes it.
    fn discards(&self, name: &str) -> bool;
}

#[derive(Clone)]
pub struct MemoryCardView {
    storage: Arc<dyn MountableStorage>,
    entry: String,
    kind: EntryKind,
}

impl MemoryCardView {
    pub fn new(
        storage: Arc<dyn MountableStorage>,
        entry: impl Into<String>,
    ) -> Result<Self, Error> {
        let entry = entry.into();
        validate_storage_path(&entry, false)?;
        let kind = storage.metadata(&entry)?.kind;
        Ok(Self {
            storage,
            entry,
            kind,
        })
    }

    pub fn storage(&self) -> &Arc<dyn MountableStorage> {
        &self.storage
    }

    pub fn entry(&self) -> &str {
        &self.entry
    }

    pub const fn kind(&self) -> EntryKind {
        self.kind
    }
}

impl fmt::Debug for MemoryCardView {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MemoryCardView")
            .field("storage", &self.storage)
            .field("entry", &self.entry)
            .field("kind", &self.kind)
            .finish()
    }
}

pub trait MemoryCard: fmt::Debug + Send + Sync {
    const RAW_RECONCILE_NAME: &'static str;

    fn storage(&self) -> &dyn Storage;

    /// The card's raw bytes, or with `codec` the emulator layout the codec builds.
    fn view(
        &self,
        primary: &[SaveDepotId],
        codec: Option<Arc<dyn FolderCodec>>,
    ) -> Result<MemoryCardView, Error>;

    fn reconcile(&self, primary: &[SaveDepotId]) -> Result<Reconcile, Error>;

    fn raw_image(&self, primary: &[SaveDepotId]) -> Result<Vec<u8>, Error>;

    fn raw_view(&self, primary: &[SaveDepotId]) -> Result<MemoryCardView, Error>
    where
        Self: Clone + Sized + 'static,
    {
        let image = self.raw_image(primary)?;
        let storage =
            crate::impls::memorycard::MemoryCardStorage::new(self.clone(), primary, image)?;
        MemoryCardView::new(
            Arc::new(crate::ReconcileStorage::new(
                storage,
                Self::RAW_RECONCILE_NAME,
            )?),
            "",
        )
    }
}
