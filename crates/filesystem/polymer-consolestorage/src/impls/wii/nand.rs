use std::sync::Arc;

use async_trait::async_trait;

use super::index;
use super::is_user_data_path;
use super::save_repo::WiiSaveLayout;
use crate::keys::{KeyDescription, KeyReader, KeyRecord};
use crate::nand::{CanonicalNand, NandLayout};
use crate::structure::{StructureEntry, require_structure};
use crate::{
    Error, KeyProjection, KeyStoreStorage, MountableStorage, Permissions, PermissionsTable,
    SaveRepo, Storage, VolumeStorage, structure,
};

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

pub struct WiiLayout;

pub type WiiNand = CanonicalNand<WiiLayout>;

#[async_trait]
impl NandLayout for WiiLayout {
    type SaveLayout = WiiSaveLayout;

    const PLATFORM: &'static str = "NINTENDO_WII";
    const DEFAULT_DEVICE: &'static str = "nand";
    const NAME: &'static str = "Wii";
    const STRUCTURE: &'static [StructureEntry<'static>] = structure![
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

    crate::nand::nand_depots!(super::depots::wad::WiiWadDepot);

    fn permissions(path: &str) -> Permissions {
        if is_user_data_path(path) {
            Permissions::READ_WRITE_EXECUTE
        } else {
            LAYOUT.get(path)
        }
    }

    fn is_minimal_complete(storage: &dyn Storage) -> bool {
        require_structure(storage, Self::STRUCTURE).is_ok()
            && index::SharedContentMap::load(storage).is_ok_and(|map| map.is_valid())
            && index::UidMap::load(storage).is_ok_and(|map| map.is_valid())
    }

    async fn compose_keys(
        _storage: &Arc<dyn VolumeStorage>,
        keys: Arc<dyn KeyReader>,
    ) -> Result<Option<Arc<dyn MountableStorage>>, Error> {
        Ok(Some(Arc::new(
            KeyStoreStorage::new(keys, WiiTickets).await?,
        )))
    }

    fn prepare_compose(storage: &dyn Storage, saves: Option<&dyn SaveRepo>) -> Result<(), Error> {
        let Some(saves) = saves else {
            return Ok(());
        };
        for entry in storage.read_dir("title", true)? {
            if let Some(id) = entry
                .path
                .strip_suffix("/content/title.tmd")
                .and_then(super::title_id_from_path)
                .filter(|id| (id >> 32) as u32 != super::SYSTEM_TITLE_HIGH)
            {
                saves.create_dir_all(&super::data_path(id))?;
            }
        }
        Ok(())
    }
}
