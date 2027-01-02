use async_trait::async_trait;
use futures::StreamExt;

use super::nand::{WiiLayout, WiiNand};
use super::{data_path, save_id_from_path};
use crate::nand::NandLayout;
use crate::savegame::icons::{IconSave, SaveIcon};
use crate::savegame::{
    DirectorySaveLayout, DirectorySaveRepo, Package, SaveBlobStream, SaveDepotId, SaveDescriptor,
};
use crate::structure::ensure_structure;
use crate::{EntryKind, Error, Storage, VersionedStorage};

pub struct WiiSaveLayout;

pub type WiiSaveRepo = DirectorySaveRepo<WiiSaveLayout>;

pub(crate) struct Save<'a> {
    pub(crate) storage: &'a dyn Storage,
    pub(crate) root: String,
}

impl WiiSaveLayout {
    const HIDDEN_RESOURCES: [&'static str; 2] = ["shared2", "title/00000001/00000002/data"];

    fn is_hidden_resource(path: &str) -> bool {
        Self::HIDDEN_RESOURCES
            .iter()
            .any(|root| path == *root || path.starts_with(&format!("{root}/")))
    }
}

#[async_trait]
impl DirectorySaveLayout for WiiSaveLayout {
    const PLATFORM: &'static str = WiiNand::PLATFORM;
    const DEBUG_NAME: &'static str = "WiiSaveRepo";
    const BLOCK_SIZE: Option<u64> = Some(128 * 1024);

    async fn initialize(root: &VersionedStorage) -> Result<(), Error> {
        root.create_dir_all("title")?;
        for entry in WiiLayout::STRUCTURE {
            if Self::is_hidden_resource(entry.as_ref().path()) {
                ensure_structure(root as &dyn Storage, std::slice::from_ref(entry))?;
            }
        }
        root.create_dir_all("title/00000001/00000002/data")
    }

    fn claims(root: &VersionedStorage, path: &str) -> bool {
        Self::is_hidden_resource(path)
            || save_id_from_path(path).is_some()
            || (path.starts_with("title") && root.exists(path))
    }

    fn infer_save_depot(package: &Package) -> SaveDepotId {
        if let Some(id) = package
            .title_id()
            .and_then(|id| u64::from_str_radix(id.trim_start_matches("0x"), 16).ok())
        {
            return SaveDepotId(id);
        }
        let serial = package
            .serial()
            .expect("a Wii package must expose a title ID or game ID")
            .as_bytes();
        assert!(serial.len() >= 4, "a Wii game ID must contain four bytes");
        let low = u32::from_be_bytes(serial[..4].try_into().unwrap());
        SaveDepotId((0x0001_0000_u64 << 32) | u64::from(low))
    }

    fn enumerate_saves(root: &VersionedStorage) -> Result<Vec<SaveDescriptor>, Error> {
        if !root.exists("title") {
            return Ok(Vec::new());
        }
        let entries = root.read_dir("title", true)?;
        let mut ids = Vec::new();
        for id in entries
            .filter(|entry| entry.metadata.kind == EntryKind::Directory)
            .filter_map(|entry| save_id_from_path(&entry.path))
        {
            let path = data_path(id.0);
            if root.exists(&path) && root.read_dir(&path, true)?.next().is_some() {
                ids.push(id);
            }
        }
        ids.sort_unstable();
        ids.dedup();
        Self::describe_saves(root, ids)
    }

    fn export_roots(_root: &VersionedStorage, id: SaveDepotId) -> Result<Vec<String>, Error> {
        Ok(vec![data_path(id.0)])
    }

    fn describe_save(root: &VersionedStorage, id: SaveDepotId) -> Result<SaveDescriptor, Error> {
        let dir = data_path(id.0);
        let timestamp = DirectorySaveRepo::<Self>::latest_mtime_required(root, &dir)?;
        let banner = crate::savegame::icons::wii::Banner::read(root, &dir);
        Ok(SaveDescriptor {
            id,
            title: banner
                .as_ref()
                .map(|banner| banner.title.clone())
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| format!("{:016x}", id.0)),
            description: banner.map_or_else(String::new, |banner| banner.description),
            timestamp,
            root_path: dir,
        })
    }

    fn read_save_icon(root: &VersionedStorage, id: SaveDepotId) -> Result<Option<SaveIcon>, Error> {
        Ok(Save {
            storage: root,
            root: data_path(id.0),
        }
        .read_icon())
    }

    async fn install_save(
        root: &VersionedStorage,
        _: crate::history::SaveTransaction<'_>,
        mut blobs: SaveBlobStream<'_>,
    ) -> Result<SaveDepotId, Error> {
        let mut id = None;
        while let Some(blob) = blobs.next().await {
            let target = blob.target_path.to_string_lossy().replace('\\', "/");
            let candidate = save_id_from_path(&target)
                .ok_or_else(|| Error::InvalidPath(format!("`{target}` is not a Wii save path")))?;
            if id.is_some_and(|id| id != candidate) {
                return Err(Error::InvalidPath(
                    "a Wii save depot cannot contain multiple title IDs".to_owned(),
                ));
            }
            id = Some(candidate);
            root.install_verified_blob(blob.bytes, blob.blake3, &target)
                .await?;
        }
        id.ok_or_else(|| Error::InvalidPath("a Wii save depot is empty".to_owned()))
    }

    fn prepare_watch(root: &VersionedStorage, saves: &[SaveDepotId]) -> Result<(), Error> {
        if saves.is_empty() {
            root.create_dir_all("title")
        } else {
            for id in saves {
                root.create_dir_all(&data_path(id.0))?;
            }
            Ok(())
        }
    }
}
