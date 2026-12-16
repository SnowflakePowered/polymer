use crate::impls::sony::save_repo::{SaveLayout, SonySaveRepo};
use crate::savegame::Package;

pub type PspSaveRepo = SonySaveRepo<PspSaveLayout>;

pub struct PspSaveLayout;

impl SaveLayout for PspSaveLayout {
    const PLATFORM: &'static str = super::PspMemoryStick::PLATFORM;
    const PROFILE_ROOT: &'static str = "PSP";
    const SAVE_ROOT: &'static str = "PSP/SAVEDATA";
    const DEBUG_NAME: &'static str = "PspSaveRepo";
    const SUB_TITLE: &'static str = "SAVEDATA_TITLE";
    const DETAIL: &'static str = "SAVEDATA_DETAIL";

    fn claims(path: &str) -> bool {
        path == Self::SAVE_ROOT
            || path
                .strip_prefix(Self::SAVE_ROOT)
                .is_some_and(|relative| relative.starts_with('/'))
    }

    fn package_id(package: &Package) -> Option<&str> {
        package.serial().or_else(|| package.title_id())
    }
}
