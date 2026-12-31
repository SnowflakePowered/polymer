use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;

use super::save_repo::VitaSaveLayout;
use crate::impls::sony::TitleId;
use crate::impls::sony::save_repo::SonySave;
use crate::keys::{KeyDescription, KeyReader, KeyRecord};
use crate::nand::{CanonicalNand, NandLayout};
use crate::structure::{StructureEntry, require_structure};
use crate::{
    EntryKind, Error, KeyProjection, KeyStoreStorage, MountableStorage, Permissions,
    PermissionsTable, Storage, VolumeStorage, structure,
};

const PERMISSIONS: PermissionsTable = PermissionsTable::new(&[
    ("", Permissions::READ_EXECUTE),
    (super::GUEST_USER_ROOT, Permissions::READ_WRITE_EXECUTE),
    ("ux0/data", Permissions::READ_WRITE_EXECUTE),
    ("ur0", Permissions::READ_WRITE_EXECUTE),
    ("ud0", Permissions::READ_WRITE_EXECUTE),
    ("vd0", Permissions::READ_WRITE_EXECUTE),
    ("tm0", Permissions::READ_WRITE_EXECUTE),
]);

struct VitaLicenses;

impl KeyProjection for VitaLicenses {
    fn path(&self, key: &KeyDescription) -> Option<String> {
        let title = key.title_id.as_deref()?;
        let valid = key.byte_length == 512
            && key.identity.namespace == "content"
            && TitleId::from_content_id(&key.identity.id) == Some(title);
        valid.then(|| format!("ux0/license/{title}/{}.rif", key.identity.id))
    }

    fn len(&self, key: &KeyDescription) -> u64 {
        key.byte_length
    }

    fn render(&self, key: &KeyRecord) -> Result<Vec<u8>, Error> {
        Ok(key.bytes.clone())
    }
}

pub struct VitaLayout;

pub type VitaNand = CanonicalNand<VitaLayout>;

#[async_trait]
impl NandLayout for VitaLayout {
    type SaveLayout = SonySave<VitaSaveLayout>;

    const PLATFORM: &'static str = "SONY_PSV";
    const DEFAULT_DEVICE: &'static str = "emmc";
    const NAME: &'static str = "Vita";
    const STRUCTURE: &'static [StructureEntry<'static>] = structure![
        "os0/",
        "pd0/",
        "sa0/",
        "tm0/nphome/",
        "ud0/",
        "ur0/",
        "vd0/registry/",
        "vd0/network/",
        "vs0/",
        "ux0/app/",
        "ux0/patch/",
        "ux0/addcont/",
        "ux0/license/",
        "ux0/user/",
        "ux0/data/",
        "ux0/music/",
        "ux0/picture/",
        "ux0/video/",
        "ux0/theme/",
        "ux0/calendar/",
        "ux0/book/",
        "ux0/mms/photo/",
        "ux0/mms/music/",
        "ux0/mms/video/",
        "ux0/pspemu/",
    ];

    crate::nand::nand_depots!(
        super::depots::VitaPupDepot,
        super::depots::VitaPkgDepot,
        super::depots::VitaDirectoryDepot
    );

    fn read_key_file(path: &Path) -> Result<Option<Vec<KeyRecord>>, Error> {
        Ok(super::VitaRif::read(path).map(|record| vec![record]))
    }

    fn permissions(path: &str) -> Permissions {
        PERMISSIONS.get(path)
    }

    fn is_minimal_complete(storage: &dyn Storage) -> bool {
        require_structure(storage, Self::STRUCTURE).is_ok()
            && storage
                .metadata("vs0/sys/external/libSceFt2.suprx")
                .is_ok_and(|metadata| metadata.kind == EntryKind::File && metadata.len > 0)
    }

    fn addon_title(package: &crate::savegame::Package) -> Option<String> {
        TitleId::code(package)
    }

    async fn compose_keys(
        storage: &Arc<dyn VolumeStorage>,
        keys: Arc<dyn KeyReader>,
    ) -> Result<Option<Arc<dyn MountableStorage>>, Error> {
        let licenses = KeyStoreStorage::new(keys, VitaLicenses).await?;
        Ok(Some(Arc::new(
            super::depots::PfsOverlay::new(storage.clone(), licenses).await?,
        )))
    }
}
