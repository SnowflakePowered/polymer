use async_trait::async_trait;

use crate::impls::sony::save_repo::{SaveLayout, SonySaveRepo};
use crate::savegame::Package;
use crate::{Error, Storage, VersionedStorage};

pub type Ps3SaveRepo = SonySaveRepo<Ps3SaveLayout>;

pub struct Ps3SaveLayout;

#[async_trait]
impl SaveLayout for Ps3SaveLayout {
    const PLATFORM: &'static str = super::Ps3Nand::PLATFORM;
    const PROFILE_ROOT: &'static str = super::GUEST_USER_ROOT;
    const SAVE_ROOT: &'static str = super::GUEST_SAVE_ROOT;
    const DEBUG_NAME: &'static str = "Ps3SaveRepo";
    const SUB_TITLE: &'static str = "SUB_TITLE";
    const DETAIL: &'static str = "DETAIL";

    async fn initialize(root: &VersionedStorage) -> Result<(), Error> {
        root.create_dir_all(&format!("{}/trophy", Self::PROFILE_ROOT))?;
        root.install_file(
            Box::new(std::io::Cursor::new(b"User")),
            &format!("{}/localusername", Self::PROFILE_ROOT),
        )
        .await?;
        Ok(())
    }

    fn claims(path: &str) -> bool {
        path.strip_prefix(Self::PROFILE_ROOT)
            .and_then(|relative| relative.strip_prefix('/'))
            .is_some_and(|relative| relative.split('/').next() != Some("exdata"))
    }

    fn package_id(package: &Package) -> Option<&str> {
        package.title_id().or_else(|| package.serial())
    }
}
