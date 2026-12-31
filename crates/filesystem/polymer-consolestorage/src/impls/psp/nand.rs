use super::save_repo::PspSaveLayout;
use crate::impls::sony::save_repo::SonySave;
use crate::nand::{CanonicalNand, NandLayout};
use crate::structure::StructureEntry;
use crate::{Permissions, PermissionsTable, structure};

const LAYOUT: PermissionsTable = PermissionsTable::new(&[
    ("", Permissions::READ_WRITE_EXECUTE),
    ("PSP/GAME", Permissions::READ_EXECUTE),
]);

pub struct PspLayout;

pub type PspMemoryStick = CanonicalNand<PspLayout>;

impl NandLayout for PspLayout {
    type SaveLayout = SonySave<PspSaveLayout>;

    const PLATFORM: &'static str = "SONY_PSP";
    const DEFAULT_DEVICE: &'static str = "ms0";
    const NAME: &'static str = "PSP";
    const STRUCTURE: &'static [StructureEntry<'static>] =
        structure!["PSP/", "PSP/GAME/", "PSP/SAVEDATA/"];

    fn permissions(path: &str) -> Permissions {
        LAYOUT.get(path)
    }
}
