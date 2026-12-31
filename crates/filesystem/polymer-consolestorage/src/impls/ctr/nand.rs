use std::sync::Arc;

use async_trait::async_trait;

use super::layout::{Archive, Layout};
use super::save_repo::CtrSaveLayout;
use crate::keys::{KeyDescription, KeyReader, KeyRecord};
use crate::nand::{CanonicalNand, NandLayout};
use crate::savegame::Package;
use crate::structure::StructureEntry;
use crate::{
    Error, KeyProjection, KeyStoreStorage, MountableStorage, Permissions, Storage, VolumeStorage,
    structure,
};

struct CtrTickets;

impl KeyProjection for CtrTickets {
    fn path(&self, key: &KeyDescription) -> Option<String> {
        let title_id = u64::from_str_radix(&key.identity.id, 16).ok()?;
        Some(format!(
            "nand/dbs/ticket.db/{title_id:016X}.{title_id:016X}.tik"
        ))
    }

    fn len(&self, _key: &KeyDescription) -> u64 {
        super::ticket::CtrTicket::SYNTHESIZED_LEN
    }

    fn render(&self, key: &KeyRecord) -> Result<Vec<u8>, Error> {
        let title_id = u64::from_str_radix(&key.identity.id, 16)
            .map_err(|_| Error::malformed(&key.identity.id, "not a 3DS title ID"))?;
        super::ticket::CtrTicket::synthesize(title_id, &key.bytes)
    }
}

pub struct CtrLayout;

pub type CtrNand = CanonicalNand<CtrLayout>;

impl CtrNand {
    pub const NEW_PLATFORM: &'static str = "NINTENDO_N3DS";
}

#[async_trait]
impl NandLayout for CtrLayout {
    type SaveLayout = CtrSaveLayout;

    const PLATFORM: &'static str = "NINTENDO_3DS";
    const DEFAULT_DEVICE: &'static str = "ctrnand";
    const NAME: &'static str = "3DS";
    const STRUCTURE: &'static [StructureEntry<'static>] = structure![
        "nand/00000000000000000000000000000000/title/",
        "nand/dbs/",
        "nand/data/00000000000000000000000000000000/",
        "sdmc/Nintendo 3DS/00000000000000000000000000000000/00000000000000000000000000000000/title/",
        "sdmc/Nintendo 3DS/00000000000000000000000000000000/00000000000000000000000000000000/extdata/00000000/",
    ];
    const SCRATCH_DIRS: &'static [&'static str] = &[Layout::NAND_RW, Layout::NAND_RO];

    crate::nand::nand_depots!(super::depots::cia::CiaDepot);

    fn supports(platform: &str) -> bool {
        matches!(platform, Self::PLATFORM | CtrNand::NEW_PLATFORM)
    }

    fn permissions(path: &str) -> Permissions {
        if path.is_empty() {
            return Permissions::READ_WRITE_EXECUTE;
        }
        if !Layout::valid_path(path) {
            return Permissions::empty();
        }
        if Layout::profile_path(path) || Archive::from_path(path).is_some() {
            return Permissions::READ_WRITE_EXECUTE;
        }
        if path.starts_with(&format!("{}/title/", Layout::SD))
            && path.split('/').any(|part| part == "content")
        {
            return Permissions::READ_EXECUTE;
        }
        if path == "sdmc" || path.starts_with("sdmc/") {
            return Permissions::READ_WRITE_EXECUTE;
        }
        Permissions::READ_EXECUTE
    }

    fn is_minimal_complete(storage: &dyn Storage) -> bool {
        [
            Layout::NAND_TITLE,
            "nand/dbs",
            Layout::NAND_DATA,
            Layout::SD,
        ]
        .iter()
        .all(|path| storage.read_dir(path, false).is_ok())
    }

    fn addon_title(package: &Package) -> Option<String> {
        let id = u64::from_str_radix(package.title_id()?.trim_start_matches("0x"), 16).ok()?;
        Some(super::depots::cia::CiaDepot::component(id).title)
    }

    async fn compose_keys(
        _storage: &Arc<dyn VolumeStorage>,
        keys: Arc<dyn KeyReader>,
    ) -> Result<Option<Arc<dyn MountableStorage>>, Error> {
        Ok(Some(Arc::new(
            KeyStoreStorage::new(keys, CtrTickets).await?,
        )))
    }
}
