use std::sync::Arc;

use crate::structure::{StructureEntry, ensure_structure, require_structure};
use async_trait::async_trait;
use uuid::Uuid;

use super::is_user_data_path;
use super::save_repo::WiiSaveRepo;
use crate::keys::{KeyDescription, KeyRecord};
use crate::nand::{NandCompletion, VirtualNand};
use crate::storage::VolumeStorage;
use crate::{
    Error, KeyProjection, KeyStoreStorage, MountableStorage, Permissions, PermissionsTable,
    SaveRepo, Storage, VersionedStorage, structure,
};

use super::index;

const LAYOUT: PermissionsTable = PermissionsTable::new(&[
    ("", Permissions::READ_WRITE_EXECUTE),
    ("import", Permissions::READ_WRITE_EXECUTE),
    ("tmp", Permissions::READ_WRITE_EXECUTE),
    ("shared2", Permissions::READ_WRITE_EXECUTE),
    ("sys/uid.sys", Permissions::READ_WRITE_EXECUTE),
    ("title/00000001", Permissions::READ_EXECUTE),
    (
        "title/00000001/00000002/data",
        Permissions::READ_WRITE_EXECUTE,
    ),
]);

struct WiiTickets;

impl KeyProjection for WiiTickets {
    fn path(&self, key: &KeyDescription) -> Option<String> {
        let title_id = u64::from_str_radix(&key.identity.id, 16).ok()?;
        Some(format!(
            "ticket/{:08x}/{:08x}.tik",
            title_id >> 32,
            title_id as u32
        ))
    }

    fn len(&self, _key: &KeyDescription) -> u64 {
        super::ticket::Ticket::SYNTHESIZED_LEN
    }

    fn render(&self, key: &KeyRecord) -> Result<Vec<u8>, Error> {
        let title_id = u64::from_str_radix(&key.identity.id, 16)
            .map_err(|_| Error::malformed(&key.identity.id, "not a Wii title ID"))?;
        super::ticket::Ticket::synthesize(title_id, &key.bytes)
    }
}

pub struct WiiNand {
    storage: Arc<dyn VolumeStorage>,
}

#[async_trait]
impl VirtualNand for WiiNand {
    crate::nand::nand_depots!(super::depots::wad::WiiWadDepot);

    async fn new_empty<St: VolumeStorage + 'static>(
        storage: St,
        id: Uuid,
        label: Option<String>,
    ) -> Result<Self, Error> {
        let storage: Arc<dyn VolumeStorage> = Arc::new(storage);
        ensure_structure(&*storage as &dyn Storage, Self::STRUCTURE)?;
        storage.brand(id, Self::PLATFORM, label.as_deref()).await?;
        Ok(Self { storage })
    }

    async fn open<St: VolumeStorage + 'static>(storage: St) -> Result<Self, Error> {
        let storage: Arc<dyn VolumeStorage> = Arc::new(storage);
        storage.require_platform(Self::PLATFORM).await?;
        Ok(Self { storage })
    }

    fn root(&self) -> Arc<dyn VolumeStorage> {
        self.storage.clone()
    }

    async fn compose(
        &self,
        saves: Option<Arc<dyn SaveRepo>>,
        keys: Arc<dyn crate::keys::KeyReader>,
    ) -> Result<Arc<dyn MountableStorage>, Error> {
        <dyn SaveRepo>::require::<WiiSaveRepo>(saves.as_ref(), "Wii")?;
        let keys = Arc::new(KeyStoreStorage::new(keys, WiiTickets).await?);
        if let Some(saves) = &saves {
            for entry in self.storage.read_dir("title", true)? {
                if let Some(id) = entry
                    .path
                    .strip_suffix("/content/title.tmd")
                    .and_then(super::title_id_from_path)
                    .filter(|id| (id >> 32) as u32 != super::SYSTEM_TITLE_HIGH)
                {
                    saves.create_dir_all(&super::data_path(id))?;
                }
            }
        }
        self.compose_standard(Some(keys), saves, &[])
    }

    fn platform(&self) -> &str {
        Self::PLATFORM
    }

    fn is_complete(&self, completion: NandCompletion) -> bool {
        match completion {
            NandCompletion::Minimal => {
                Self::has_structure(&*self.storage)
                    && index::SharedContentMap::load(&*self.storage).is_ok_and(|map| map.is_valid())
                    && index::UidMap::load(&*self.storage).is_ok_and(|map| map.is_valid())
            }
            NandCompletion::Full | NandCompletion::Verified => false,
        }
    }

    fn permissions(&self, path: &str) -> Permissions {
        if is_user_data_path(path) {
            Permissions::READ_WRITE_EXECUTE
        } else {
            LAYOUT.get(path)
        }
    }
}

impl WiiNand {
    pub const PLATFORM: &str = "NINTENDO_WII";

    const STRUCTURE: &[StructureEntry<'static>] = structure![
        "import/",
        "meta/",
        "shared1/",
        "shared1/content.map": b"",
        "shared2/",
        "shared2/ec/",
        "shared2/ec/shopsetu.log": &[0u8; 32],
        "shared2/menu/",
        "shared2/menu/FaceLib/",
        "shared2/succession/",
        "shared2/succession/shop.log": &[0u8; 32],
        "shared2/sys/",
        "shared2/wc24/",
        "sys/",
        "sys/uid.sys": index::INITIAL_UID_SYS,
        "ticket/",
        "ticket/00000001/",
        "ticket/00010001/",
        "title/",
        "title/00000001/",
        "title/00010000/",
        "title/00010001/",
        "tmp/",
    ];

    pub(crate) fn has_structure(storage: &dyn Storage) -> bool {
        require_structure(storage, Self::STRUCTURE).is_ok()
    }

    pub async fn new_save_repo(
        storage: VersionedStorage,
        id: Uuid,
        label: Option<String>,
    ) -> Result<Arc<dyn SaveRepo>, Error> {
        WiiSaveRepo::create(storage, id, label).await
    }

    pub async fn open_save_repo(storage: VersionedStorage) -> Result<Arc<dyn SaveRepo>, Error> {
        WiiSaveRepo::open(storage).await
    }
}
