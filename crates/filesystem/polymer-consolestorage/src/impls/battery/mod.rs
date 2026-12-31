use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use uuid::Uuid;

use crate::impls::memorycard::FolderCodecStorage;
use crate::savegame::icons::SaveIcon;
use crate::savegame::{
    Package, SaveBlob, SaveDepot, SaveDepotId, SaveDescriptor, SaveGameSink, SaveWatcher,
};
use crate::storage::VolumeOverlay;
use crate::{
    BatteryFolderSave, BoxFuture, Error, FolderBuild, FolderCodec, FolderFiles, FolderSave,
    MountableStorage, ReconcileStorage, SaveRepo, SaveVersioning, Storage, VersionedStorage,
    VolumeStorage,
};

const SAVE_FILE: &str = "save.bin";
const RTC_FILE: &str = "rtc.bin";
const ARES_RTC_FILE: &str = "ares.rtc";
const PARTS: [&str; 3] = [SAVE_FILE, RTC_FILE, ARES_RTC_FILE];
const SAVE_DEPOT: SaveDepotId = SaveDepotId(0);
const SETTLE_TIME: Duration = Duration::from_secs(2);

pub const PLATFORMS: &[&str] = &[
    "NINTENDO_GB",
    "NINTENDO_GBC",
    "NINTENDO_GBA",
    "NINTENDO_NDS",
    "NINTENDO_NES",
    "NINTENDO_SNES",
    "NINTENDO_N64",
    "NINTENDO_VB",
    "SEGA_GG",
    "SEGA_SMS",
    "SEGA_GEN",
    "SEGA_32X",
    "BANDAI_WS",
    "BANDAI_WSC",
    "SNK_NGP",
    "SNK_NGPC",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatteryIdentitySource {
    TitleId(String),
    Serial(String),
    BinaryDigest(String),
}

impl BatteryIdentitySource {
    fn from_package(package: &Package) -> Option<Self> {
        package
            .title_id()
            .filter(|value| !value.is_empty())
            .map(|value| Self::TitleId(value.to_owned()))
            .or_else(|| {
                package
                    .serial()
                    .filter(|value| !value.is_empty())
                    .map(|value| Self::Serial(value.to_owned()))
            })
            .or_else(|| {
                package
                    .binary_digest()
                    .filter(|value| !value.is_empty())
                    .map(|value| Self::BinaryDigest(value.to_owned()))
            })
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::TitleId(_) => "titleId",
            Self::Serial(_) => "serial",
            Self::BinaryDigest(_) => "binaryDigest",
        }
    }

    fn bytes(&self) -> &[u8] {
        match self {
            Self::TitleId(value) | Self::Serial(value) | Self::BinaryDigest(value) => {
                value.as_bytes()
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatteryIdentity {
    digest: [u8; 32],
    title: String,
}

impl BatteryIdentity {
    pub fn new(platform: &str, title: impl Into<String>, source: BatteryIdentitySource) -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"polymer:battery-save:v1\0");
        hasher.update(platform.as_bytes());
        hasher.update(b"\0");
        hasher.update(source.kind().as_bytes());
        hasher.update(b"\0");
        hasher.update(source.bytes());
        Self {
            digest: *hasher.finalize().as_bytes(),
            title: title.into(),
        }
    }

    pub fn from_package(
        platform: &str,
        title: impl Into<String>,
        package: &Package,
    ) -> Result<Self, Error> {
        let source = BatteryIdentitySource::from_package(package).ok_or_else(|| {
            Error::Unsupported(
                "battery save identity requires a title ID, serial, or binary digest".to_owned(),
            )
        })?;
        Ok(Self::new(platform, title, source))
    }

    /// The stable per-game profile ID. Version 8 marks the UUID payload as
    /// application-defined while retaining 122 bits of the identity digest.
    pub fn profile_id(&self) -> Uuid {
        let mut bytes: [u8; 16] = self.digest[..16].try_into().unwrap();
        bytes[6] = (bytes[6] & 0x0f) | 0x80;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        Uuid::from_bytes(bytes)
    }

    pub fn in_profile(mut self, profile: &str) -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"polymer:battery-profile:v1\0");
        hasher.update(&self.digest);
        hasher.update(profile.as_bytes());
        self.digest = *hasher.finalize().as_bytes();
        self
    }

    pub fn title(&self) -> &str {
        &self.title
    }
}

#[derive(Clone)]
pub struct BatterySaveView {
    storage: Arc<dyn MountableStorage>,
    entry: String,
}

impl BatterySaveView {
    pub fn storage(&self) -> &Arc<dyn MountableStorage> {
        &self.storage
    }

    pub fn entry(&self) -> &str {
        &self.entry
    }

    pub fn depot(&self) -> SaveDepotId {
        SAVE_DEPOT
    }
}

impl fmt::Debug for BatterySaveView {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BatterySaveView")
            .field("entry", &self.entry)
            .field("depot", &SAVE_DEPOT)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub struct BatterySaveRepo {
    root: Arc<VersionedStorage>,
    platform: String,
    title: String,
}

impl BatterySaveRepo {
    pub const SAVE_DEPOT: SaveDepotId = SAVE_DEPOT;

    pub fn supports(platform: &str) -> bool {
        PLATFORMS.contains(&platform)
    }

    pub(crate) async fn create(
        storage: VersionedStorage,
        id: Uuid,
        platform: &str,
        label: Option<String>,
    ) -> Result<Arc<dyn SaveRepo>, Error> {
        if !Self::supports(platform) {
            return Err(Error::Unsupported(format!(
                "battery saves are not supported for `{platform}`"
            )));
        }
        let title = label
            .as_deref()
            .filter(|title| !title.is_empty())
            .unwrap_or("Battery save")
            .to_owned();
        let root = Arc::new(storage);
        root.create(SAVE_FILE)?.sync()?;
        root.brand(id, platform, label.as_deref()).await?;
        Ok(Arc::new(Self {
            root,
            platform: platform.to_owned(),
            title,
        }))
    }

    pub(crate) async fn open(storage: VersionedStorage) -> Result<Arc<dyn SaveRepo>, Error> {
        let root = Arc::new(storage);
        let metadata = root.require_volumeinfo().await?;
        if !Self::supports(&metadata.platform) {
            return Err(Error::Unsupported(format!(
                "battery saves are not supported for `{}`",
                metadata.platform
            )));
        }
        let title = metadata
            .label
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| "Battery save".to_owned());
        Ok(Arc::new(Self {
            root,
            platform: metadata.platform,
            title,
        }))
    }

    /// The raw `save.bin`, or with `codec` the one file the codec builds from the stored
    /// parts, which it also receives as context.
    pub fn view(
        self: &Arc<Self>,
        codec: Option<Arc<dyn FolderCodec>>,
    ) -> Result<BatterySaveView, Error> {
        let Some(codec) = codec else {
            if !self.root.exists(SAVE_FILE) {
                self.root.create(SAVE_FILE)?.sync()?;
            }
            return Ok(BatterySaveView {
                storage: self.root.clone(),
                entry: SAVE_FILE.to_owned(),
            });
        };
        let mut parts = FolderFiles::new();
        for part in PARTS {
            if let Some(bytes) = self.read_part(part)? {
                parts.insert(part.to_owned(), bytes.into());
            }
        }
        let input = FolderBuild {
            context: parts.clone(),
            saves: vec![FolderSave::Battery(BatteryFolderSave {
                name: "battery".to_owned(),
                parts,
            })],
        };
        let repo = self.clone();
        let storage = FolderCodecStorage::new(codec, input, move |split| {
            let parts = split
                .entries
                .into_iter()
                .find_map(|entry| match entry.save {
                    Some(FolderSave::Battery(save)) => Some(save.parts),
                    _ => None,
                })
                .unwrap_or_default();
            let _pass = repo.root.hold_writes();
            for (part, bytes) in parts {
                if PARTS.contains(&part.as_str()) {
                    repo.root.write_if_changed(&part, &bytes)?;
                }
            }
            Ok(())
        })?;
        let [entry] = <[String; 1]>::try_from(storage.file_names()).map_err(|_| {
            Error::Unsupported("a battery codec must build exactly one file".to_owned())
        })?;
        Ok(BatterySaveView {
            storage: Arc::new(ReconcileStorage::new(storage, "battery-codec")?),
            entry,
        })
    }

    fn read_part(&self, part: &str) -> Result<Option<Vec<u8>>, Error> {
        if !self.root.exists(part) {
            return Ok(None);
        }
        self.root.read_bytes(part).map(Some)
    }

    fn describe(&self, id: SaveDepotId) -> Result<SaveDescriptor, Error> {
        if id != SAVE_DEPOT || !self.root.exists(SAVE_FILE) {
            return Err(Error::not_found("battery save"));
        }
        Ok(SaveDescriptor {
            id: SAVE_DEPOT,
            title: self.title.clone(),
            description: format!("{} battery save", self.platform),
            timestamp: self.root.metadata(SAVE_FILE)?.mtime,
            root_path: String::new(),
        })
    }
}

impl VolumeOverlay for BatterySaveRepo {
    fn inner(&self) -> &dyn VolumeStorage {
        self.root.as_ref()
    }
}

#[async_trait]
impl SaveRepo for BatterySaveRepo {
    fn versioning(&self) -> &SaveVersioning {
        self.root.versioning()
    }

    fn read_save_icon(&self, _id: SaveDepotId) -> Result<Option<SaveIcon>, Error> {
        Ok(None)
    }
}

impl SaveGameSink for BatterySaveRepo {
    fn infer_save_depot(&self, _package: &Package) -> SaveDepotId {
        SAVE_DEPOT
    }

    fn enumerate_saves(&self) -> Result<Vec<SaveDescriptor>, Error> {
        if !self.root.exists(SAVE_FILE) {
            return Ok(Vec::new());
        }
        Ok(vec![self.describe(SAVE_DEPOT)?])
    }

    fn export_save(&self, id: &SaveDepotId) -> Result<SaveDepot, Error> {
        let save_descriptor = self.describe(*id)?;
        let mut blobs = Vec::new();
        for entry in PARTS.into_iter().filter(|entry| self.root.exists(entry)) {
            let bytes = self.root.read_bytes(entry)?;
            blobs.push(SaveBlob {
                target_path: PathBuf::from(entry),
                blake3: *blake3::hash(&bytes).as_bytes(),
                bytes,
            });
        }
        Ok(SaveDepot {
            save_descriptor,
            blobs,
        })
    }

    fn install_save<'a>(
        &'a self,
        _: crate::history::SaveTransaction<'a>,
        mut blobs: crate::savegame::SaveBlobStream<'a>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>> {
        Box::pin(async move {
            let mut installed = Vec::new();
            while let Some(blob) = blobs.next().await {
                let entry = PARTS
                    .into_iter()
                    .find(|entry| blob.target_path.as_path() == std::path::Path::new(entry))
                    .filter(|entry| !installed.contains(entry))
                    .ok_or_else(|| {
                        Error::InvalidPath(
                            "a battery save depot may contain only save.bin, rtc.bin and ares.rtc"
                                .to_owned(),
                        )
                    })?;
                self.root
                    .install_verified_blob(blob.bytes, blob.blake3, entry)
                    .await?;
                installed.push(entry);
            }
            self.describe(SAVE_DEPOT)
        })
    }

    fn remove_save_files(&self, removal: &crate::savegame::SaveRemoval) -> Result<(), Error> {
        removal.remove(self.root.as_ref())
    }

    fn watch_saves(&self, saves: &[SaveDepotId]) -> Result<SaveWatcher, Error> {
        let activity = self.root.watch()?.ok_or_else(|| {
            Error::Unsupported(format!("{} cannot watch battery saves", self.platform))
        })?;
        Ok(SaveWatcher::with_settle(
            saves.to_vec(),
            activity,
            SETTLE_TIME,
        ))
    }
}
