use std::path::Path;

use async_trait::async_trait;

use super::sdslot::SaveSlots;
use crate::impls::sony::save_repo::{SaveLayout, SaveSlot, SonySaveRepo};
use crate::savegame::Package;
use crate::{Error, Storage, VersionedStorage};

pub type VitaSaveRepo = SonySaveRepo<VitaSaveLayout>;

pub struct VitaSaveLayout;

#[async_trait]
impl SaveLayout for VitaSaveLayout {
    const PLATFORM: &'static str = super::VitaNand::PLATFORM;
    const PROFILE_ROOT: &'static str = super::GUEST_USER_ROOT;
    const SAVE_ROOT: &'static str = super::GUEST_SAVE_ROOT;
    const DEBUG_NAME: &'static str = "VitaSaveRepo";
    const SUB_TITLE: &'static str = "SUB_TITLE";
    const DETAIL: &'static str = "DETAIL";

    async fn initialize(root: &VersionedStorage) -> Result<(), Error> {
        root.create_dir_all(&format!("{}/trophy", Self::PROFILE_ROOT))
    }

    fn claims(path: &str) -> bool {
        path == Self::PROFILE_ROOT
            || path
                .strip_prefix(Self::PROFILE_ROOT)
                .is_some_and(|tail| tail.starts_with('/'))
    }

    fn package_id(package: &Package) -> Option<&str> {
        package.title_id().or_else(|| package.serial())
    }

    fn slot(root: &VersionedStorage, directory: &str) -> Option<SaveSlot> {
        SaveSlots::read(root, directory)
    }

    fn app_root(entrypoint: &Path) -> Option<&Path> {
        entrypoint.parent()
    }
}
