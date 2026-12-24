use super::save_repo::VitaSaveLayout;
use crate::impls::sony::save_repo::SonySave;
use crate::nand::{CanonicalNand, NandLayout};
use crate::structure::{StructureEntry, require_structure};
use crate::{EntryKind, Permissions, PermissionsTable, Storage, structure};

const PERMISSIONS: PermissionsTable = PermissionsTable::new(&[
    ("", Permissions::READ_EXECUTE),
    (super::GUEST_USER_ROOT, Permissions::READ_WRITE_EXECUTE),
    ("ux0/data", Permissions::READ_WRITE_EXECUTE),
    ("ur0", Permissions::READ_WRITE_EXECUTE),
    ("ud0", Permissions::READ_WRITE_EXECUTE),
    ("vd0", Permissions::READ_WRITE_EXECUTE),
    ("tm0", Permissions::READ_WRITE_EXECUTE),
]);

pub struct VitaLayout;

pub type VitaNand = CanonicalNand<VitaLayout>;

impl NandLayout for VitaLayout {
    type SaveLayout = SonySave<VitaSaveLayout>;

    const PLATFORM: &'static str = "SONY_PSV";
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

    crate::nand::nand_depots!(super::depots::VitaPupDepot, super::depots::VitaDirectoryDepot);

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
        crate::impls::sony::TitleId::code(package)
    }
}
