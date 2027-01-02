use super::WiiNand;
use crate::{
    Error, Storage, VersionedStorage,
    savegame::{
        DirectorySaveLayout, DirectorySaveRepo, Package, SaveBlobStream, SaveDepotId,
        SaveDescriptor,
    },
};
use futures::StreamExt;
use std::sync::Arc;

pub struct CardLayout;
pub type SdCard = DirectorySaveRepo<CardLayout>;

impl crate::MemoryCard for SdCard {
    fn prepare(
        self: Arc<Self>,
        _: Option<&Package>,
        state: std::path::PathBuf,
        layers: &[crate::nand::ModLayer],
    ) -> std::io::Result<Arc<dyn crate::MemoryCardSession>> {
        Ok(Arc::new(crate::savegame::sdcard::CardSession::prepare(
            self, state, layers,
        )?))
    }
}

impl SdCard {
    pub const DEFAULT_DEVICE: &'static str = "sd";
}

#[async_trait::async_trait]
impl DirectorySaveLayout for CardLayout {
    const PLATFORM: &'static str = WiiNand::PLATFORM;
    const DEBUG_NAME: &'static str = "WiiSdCard";

    async fn initialize(root: &VersionedStorage) -> Result<(), Error> {
        root.create_dir_all("card")
    }
    fn claims(_: &VersionedStorage, path: &str) -> bool {
        path == "card" || path.starts_with("card/")
    }
    fn infer_save_depot(_: &Package) -> SaveDepotId {
        SaveDepotId(1)
    }
    fn enumerate_saves(root: &VersionedStorage) -> Result<Vec<SaveDescriptor>, Error> {
        if !root.exists("card") || root.read_dir("card", false)?.next().is_none() {
            return Ok(Vec::new());
        }
        Self::describe_saves(root, [SaveDepotId(1)])
    }
    fn export_roots(_: &VersionedStorage, id: SaveDepotId) -> Result<Vec<String>, Error> {
        if id.0 != 1 {
            return Err(Error::InvalidPath(id.0.to_string()));
        }
        Ok(vec!["card".into()])
    }
    fn describe_save(root: &VersionedStorage, id: SaveDepotId) -> Result<SaveDescriptor, Error> {
        Ok(SaveDescriptor {
            id,
            title: "SD card".into(),
            description: String::new(),
            timestamp: SdCard::latest_mtime_required(root, "card")?,
            root_path: "card".into(),
        })
    }
    async fn install_save(
        root: &VersionedStorage,
        _: crate::history::SaveTransaction<'_>,
        mut blobs: SaveBlobStream<'_>,
    ) -> Result<SaveDepotId, Error> {
        while let Some(blob) = blobs.next().await {
            let path = blob.target_path.to_string_lossy().replace('\\', "/");
            if !path.starts_with("card/") || path.split('/').any(|p| matches!(p, "" | "." | "..")) {
                return Err(Error::InvalidPath(path));
            }
            root.install_verified_blob(blob.bytes, blob.blake3, &path)
                .await?;
        }
        Ok(SaveDepotId(1))
    }
}
