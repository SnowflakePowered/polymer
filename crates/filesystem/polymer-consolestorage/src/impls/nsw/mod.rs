mod depot;
pub use depot::SwitchDepot;
mod directory;
mod firmware;
mod index;
mod keys;
mod save;

use crate::installable::DepotType;
use crate::keys::KeyRecord;
use crate::nand::composition::{ComponentRevision, NandComposer};
use crate::nand::{CanonicalNand, NandLayout};
use crate::savegame::{Package, SaveDepotId};
use crate::structure::StructureEntry;
use crate::{Error, Permissions, PermissionsTable, SaveRepo, Storage, structure};
use keys::SwitchKeys;
use save::SwitchSaveLayout;
use std::path::Path;

pub struct SwitchLayout;
pub type SwitchNand = CanonicalNand<SwitchLayout>;

impl SwitchLayout {
    pub fn application(package: &Package) -> Option<SaveDepotId> {
        let id = package.title_id()?;
        let id = id
            .strip_prefix("0x")
            .or_else(|| id.strip_prefix("0X"))
            .unwrap_or(id);
        let value = Self::title_id(id)? & !0x800;
        (value & 0xfff == 0).then_some(SaveDepotId(value))
    }

    fn title_id(id: &str) -> Option<u64> {
        if id.len() != 16 || !id.starts_with("0100") {
            return None;
        }
        u64::from_str_radix(id, 16).ok()
    }

    fn parse_id(id: &str) -> Option<SaveDepotId> {
        let value = Self::title_id(id)?;
        (value & 0xfff == 0 && !id.bytes().any(|b| b.is_ascii_uppercase()))
            .then_some(SaveDepotId(value))
    }

    fn matches_component(revision: &ComponentRevision) -> bool {
        let component = &revision.component;
        let id = revision.artifact.id();
        if revision.artifact.depot_type() == DepotType::System {
            return id == "firmware"
                && component.title == id
                && component.root == "system/Contents/registered";
        }
        let Some(parent) = Self::parse_id(&component.title) else {
            return false;
        };
        let Some(value) = Self::title_id(id) else {
            return false;
        };
        let offset = value.checked_sub(parent.0);
        let kind = match offset {
            Some(0) => DepotType::App,
            Some(0x800) => DepotType::AppUpdate,
            Some(0x1001..=0x1fff) => DepotType::AppContent,
            _ => return false,
        };
        kind == revision.artifact.depot_type()
            && component.root == format!("user/Contents/registered/{value:016x}")
    }
}

impl NandLayout for SwitchLayout {
    type SaveLayout = SwitchSaveLayout;

    const PLATFORM: &'static str = "NINTENDO_NSW";
    const DEFAULT_DEVICE: &'static str = "emmc";
    const NAME: &'static str = "Nintendo Switch";
    const STRUCTURE: &'static [StructureEntry<'static>] = structure![
        "safe/",
        "safe/Contents/",
        "safe/Contents/registered/",
        "safe/Contents/placehld/",
        "safe/save/",
        "system/",
        "system/save/",
        "system/saveMeta/",
        "system/Contents/",
        "system/Contents/registered/",
        "system/Contents/placehld/",
        "user/",
        "user/save/",
        "user/saveMeta/",
        "user/Album/",
        "user/temp/",
        "user/Contents/",
        "user/Contents/registered/",
        "user/Contents/placehld/",
    ];
    const SCRATCH_DIRS: &'static [&'static str] = &["temp", "user/temp"];

    crate::nand::nand_depots!(firmware::SwitchFirmware);

    fn is_minimal_complete(storage: &dyn Storage) -> bool {
        SwitchNand::has_structure(storage) && firmware::SwitchFirmware::complete(storage)
    }

    fn prepare_compose(_: &dyn Storage, saves: Option<&dyn SaveRepo>) -> Result<(), Error> {
        if let Some(saves) = saves {
            index::Index::load(saves)?.publish(saves)?;
        }
        Ok(())
    }

    fn read_key_file(path: &Path) -> Result<Option<Vec<KeyRecord>>, Error> {
        SwitchKeys::read(path)
    }

    fn permissions(path: &str) -> Permissions {
        const LAYOUT: PermissionsTable = PermissionsTable::new(&[
            ("", Permissions::READ_WRITE_EXECUTE),
            ("safe/Contents", Permissions::READ_EXECUTE),
            ("system/Contents", Permissions::READ_EXECUTE),
            ("user/Contents", Permissions::READ_EXECUTE),
        ]);
        LAYOUT.get(path)
    }

    fn addon_title(package: &Package) -> Option<String> {
        Self::application(package).map(|id| format!("{:016x}", id.0))
    }
}

impl NandComposer for SwitchLayout {
    fn validate(&self, revision: &ComponentRevision) -> Result<(), Error> {
        let component = &revision.component;
        if !Self::matches_component(revision)
            || component.id != component.root
            || !revision.metadata.is_null()
        {
            return Err(Error::HistoryConflict("invalid Switch component".into()));
        }
        Ok(())
    }
}
