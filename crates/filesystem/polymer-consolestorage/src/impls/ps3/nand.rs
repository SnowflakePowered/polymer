use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;

use super::save_repo::Ps3SaveLayout;
use crate::impls::sony::save_repo::SonySave;
use crate::keys::{KeyDescription, KeyReader, KeyRecord};
use crate::nand::{CanonicalNand, NandLayout};
use crate::structure::{StructureEntry, require_structure};
use crate::{
    EntryKind, Error, KeyProjection, KeyStoreStorage, MountableStorage, Permissions,
    PermissionsTable, Storage, VolumeStorage, structure,
};

const LAYOUT: PermissionsTable = PermissionsTable::new(&[
    ("", Permissions::READ_EXECUTE),
    ("dev_hdd1", Permissions::READ_WRITE_EXECUTE),
    ("dev_hdd0/tmp", Permissions::READ_WRITE_EXECUTE),
    ("dev_hdd0/cache", Permissions::READ_WRITE_EXECUTE),
    (super::GUEST_USER_ROOT, Permissions::READ_WRITE_EXECUTE),
    (super::GUEST_SAVE_ROOT, Permissions::READ_WRITE_EXECUTE),
    ("dev_hdd0/home/00000001/exdata", Permissions::READ_EXECUTE),
]);

struct Ps3Licenses;

impl KeyProjection for Ps3Licenses {
    fn path(&self, key: &KeyDescription) -> Option<String> {
        (key.byte_length == 16
            && crate::impls::sony::TitleId::from_content_id(&key.identity.id).is_some())
        .then(|| format!("{}/exdata/{}.rap", super::GUEST_USER_ROOT, key.identity.id))
    }

    fn len(&self, key: &KeyDescription) -> u64 {
        key.byte_length
    }

    fn render(&self, key: &KeyRecord) -> Result<Vec<u8>, Error> {
        Ok(key.bytes.clone())
    }
}

pub struct Ps3Layout;

pub type Ps3Nand = CanonicalNand<Ps3Layout>;

#[async_trait]
impl NandLayout for Ps3Layout {
    type SaveLayout = SonySave<Ps3SaveLayout>;

    const PLATFORM: &'static str = "SONY_PS3";
    const DEFAULT_DEVICE: &'static str = "hdd";
    const NAME: &'static str = "PlayStation 3";
    const STRUCTURE: &'static [StructureEntry<'static>] = structure![
        "dev_flash/",
        "dev_flash2/",
        "dev_flash3/",
        "dev_hdd0/",
        "dev_hdd0/cache/",
        "dev_hdd0/game/",
        "dev_hdd0/home/",
        "dev_hdd0/home/00000001/",
        "dev_hdd0/home/00000001/exdata/",
        "dev_hdd0/tmp/",
        "dev_hdd1/",
        "dev_hdd1/caches/",
    ];

    crate::nand::nand_depots!(super::depots::Ps3PupDepot, super::depots::Ps3PkgDepot);

    fn read_key_file(path: &Path) -> Result<Option<Vec<KeyRecord>>, Error> {
        if path.is_file()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("rap"))
        {
            return Ok(Some(vec![super::rap::Rap::read(path)?]));
        }
        Ok(None)
    }

    fn permissions(path: &str) -> Permissions {
        LAYOUT.get(path)
    }

    fn is_minimal_complete(storage: &dyn Storage) -> bool {
        require_structure(storage, Self::STRUCTURE).is_ok()
            && storage
                .metadata("dev_flash/sys/external/liblv2.sprx")
                .is_ok_and(|metadata| metadata.kind == EntryKind::File && metadata.len > 0)
    }

    fn addon_title(package: &crate::savegame::Package) -> Option<String> {
        crate::impls::sony::TitleId::code(package).map(|code| format!("dev_hdd0/game/{code}"))
    }

    async fn compose_keys(
        _storage: &Arc<dyn VolumeStorage>,
        keys: Arc<dyn KeyReader>,
    ) -> Result<Option<Arc<dyn MountableStorage>>, Error> {
        Ok(Some(Arc::new(
            KeyStoreStorage::new(keys, Ps3Licenses).await?,
        )))
    }
}
