use std::collections::BTreeSet;
use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use uuid::Uuid;

use super::{
    CtrNand,
    layout::{Archive, Layout},
    smdh::ExtdataIcon,
};
use crate::savegame::icons::SaveIcon;
use crate::savegame::{
    DirectorySaveLayout, DirectorySaveRepo, Package, SaveBlobStream, SaveDepotId, SaveDescriptor,
};
use crate::{
    AttachmentScope, EntryKind, Error, SaveAttachmentKind, SaveRepo, Storage, VersionedStorage,
};

pub struct CtrSaveLayout;

pub type CtrSaveRepo = DirectorySaveRepo<CtrSaveLayout>;

impl CtrSaveRepo {
    pub async fn create(
        storage: VersionedStorage,
        id: Uuid,
        platform: &str,
        label: Option<String>,
    ) -> Result<Arc<dyn SaveRepo>, Error> {
        Self::create_for_platform(storage, id, platform, label).await
    }
}

impl CtrSaveLayout {
    fn archive_root(root: &VersionedStorage, id: SaveDepotId) -> Result<String, Error> {
        let archive = Archive::from_id(id)
            .ok_or_else(|| Error::InvalidPath(format!("invalid 3DS save ID {:016x}", id.0)))?;
        let canonical = archive.root();
        let mut resolved = String::new();
        for component in canonical.split('/') {
            let name = root
                .read_dir(&resolved, false)
                .ok()
                .and_then(|mut entries| {
                    entries.find(|entry| entry.name.eq_ignore_ascii_case(component))
                })
                .map(|entry| entry.name)
                .unwrap_or_else(|| component.to_owned());
            if !resolved.is_empty() {
                resolved.push('/');
            }
            resolved.push_str(&name);
        }
        Ok(resolved)
    }
}

#[async_trait]
impl DirectorySaveLayout for CtrSaveLayout {
    const PLATFORM: &'static str = CtrNand::PLATFORM;
    const NAME: &'static str = "3DS profile";
    const DEBUG_NAME: &'static str = "CtrSaveRepo";
    const BLOCK_SIZE: Option<u64> = Some(128 * 1024);

    fn supports(platform: &str) -> bool {
        CtrNand::supports(platform)
    }

    async fn initialize(root: &VersionedStorage) -> Result<(), Error> {
        for path in [
            format!("{}/title", Layout::SD),
            format!("{}/extdata/00000000", Layout::SD),
            format!("{}/sysdata", Layout::NAND_DATA),
            format!("{}/extdata/00048000", Layout::NAND_DATA),
        ] {
            root.create_dir_all(&path)?;
        }
        Ok(())
    }

    fn claims(root: &VersionedStorage, path: &str) -> bool {
        if !Layout::valid_path(path) {
            return false;
        }
        Layout::profile_path(path)
            || Archive::from_path(path).is_some()
            || (path.starts_with("sdmc/") && root.exists(path))
    }

    fn infer_save_depot(package: &Package) -> SaveDepotId {
        let id = package
            .title_id()
            .and_then(|raw| u64::from_str_radix(raw.trim_start_matches("0x"), 16).ok())
            .expect("a 3DS package must expose a hexadecimal title ID");
        let id = match id >> 32 {
            0x0004000e | 0x0004008c => (0x00040000_u64 << 32) | (id & 0xffffffff),
            _ => id,
        };
        Archive::from_id(SaveDepotId(id))
            .filter(|archive| matches!(archive, Archive::Title(_)))
            .expect("a 3DS package must expose a CTR title ID")
            .id()
    }

    fn save_ids(root: &VersionedStorage) -> Vec<SaveDepotId> {
        let Ok(entries) = root.read_dir(Layout::SD, true) else {
            return Vec::new();
        };
        entries
            .filter(|entry| entry.metadata.kind == EntryKind::File)
            .filter_map(|entry| Archive::from_path(&entry.path).map(Archive::id))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    fn export_roots(root: &VersionedStorage, id: SaveDepotId) -> Result<Vec<String>, Error> {
        Ok(vec![Self::archive_root(root, id)?])
    }

    fn describe_save(root: &VersionedStorage, id: SaveDepotId) -> Result<SaveDescriptor, Error> {
        let dir = Self::archive_root(root, id)?;
        let timestamp = DirectorySaveRepo::<Self>::latest_mtime_required(root, &dir)?;
        let metadata = matches!(Archive::from_id(id), Some(Archive::Extdata(_)))
            .then(|| ExtdataIcon::read(root, &dir))
            .flatten();
        let (title, description) = metadata.map(|icon| icon.description()).unwrap_or_default();
        let title = if title.is_empty() {
            root.versioning()
                .attachment(id, AttachmentScope::History, SaveAttachmentKind::Title)?
                .and_then(|title| String::from_utf8(title).ok())
                .unwrap_or_else(|| format!("{:016x}", id.0))
        } else {
            title
        };
        Ok(SaveDescriptor {
            id,
            title,
            description,
            timestamp,
            root_path: dir,
        })
    }

    fn read_save_icon(root: &VersionedStorage, id: SaveDepotId) -> Result<Option<SaveIcon>, Error> {
        if !matches!(Archive::from_id(id), Some(Archive::Extdata(_))) {
            return Ok(None);
        }
        Ok(ExtdataIcon::read(root, &Self::archive_root(root, id)?).map(|icon| icon.image()))
    }

    async fn describe_launch(
        root: &VersionedStorage,
        package: &Package,
        path: &Path,
    ) -> Result<(), Error> {
        let titled = package
            .title_id()
            .and_then(|raw| u64::from_str_radix(raw.trim_start_matches("0x"), 16).ok())
            .and_then(|id| Archive::from_id(SaveDepotId(id)))
            .is_some_and(|archive| matches!(archive, Archive::Title(_)));
        let Some(smdh) = titled.then(|| ExtdataIcon::from_game(path)).flatten() else {
            return Ok(());
        };
        let id = Self::infer_save_depot(package);
        let versioning = root.versioning();
        for (kind, bytes) in [
            (SaveAttachmentKind::Icon, smdh.image().encode()?),
            (SaveAttachmentKind::Title, smdh.description().0.into_bytes()),
        ] {
            if bytes.is_empty()
                || versioning
                    .attachment(id, AttachmentScope::History, kind)?
                    .as_ref()
                    == Some(&bytes)
            {
                continue;
            }
            versioning
                .attach(
                    id,
                    AttachmentScope::History,
                    kind,
                    Box::new(Cursor::new(bytes)),
                )
                .await?;
        }
        Ok(())
    }

    async fn install_save(
        root: &VersionedStorage,
        blobs: SaveBlobStream<'_>,
    ) -> Result<SaveDepotId, Error> {
        let import = super::import::SaveImport::read(blobs).await?;
        for (path, bytes) in import.files {
            root.install_file(Box::new(Cursor::new(bytes)), &path)
                .await?;
        }
        Ok(import.archive.id())
    }
}
