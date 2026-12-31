use super::DepotType;
use crate::{Error, impls::nsw::SwitchDepot, keys::KeyReader, nand::NandLayout, savegame::Package};
use std::path::Path;

#[derive(Clone, Debug)]
pub struct PackageAddon {
    pub title: String,
    pub id: String,
    pub kind: DepotType,
    pub version: u32,
    pub member: Option<String>,
}

#[derive(Default)]
pub struct FileTitle {
    pub application: Option<String>,
    pub serial: Option<String>,
    pub addons: Vec<PackageAddon>,
    pub digest: String,
}

#[allow(async_fn_in_trait)]
pub trait FileDepot {
    type Layout: NandLayout;

    fn extension(path: &Path) -> Result<&'static str, Error>;

    async fn open(path: &Path, keys: &dyn KeyReader) -> Result<FileTitle, Error>;
}

macro_rules! file_depots {
    ($($depot:ty),+ $(,)?) => {
        pub fn supports(platform: &str) -> bool {
            $(<<$depot as FileDepot>::Layout>::supports(platform))||+
        }

        pub fn extension(platform: &str, path: &Path) -> Result<Option<&'static str>, Error> {
            $(if <<$depot as FileDepot>::Layout>::supports(platform) {
                return <$depot>::extension(path).map(Some);
            })+
            Ok(None)
        }

        pub fn addon_title(platform: &str, package: &Package) -> Option<String> {
            $(if <<$depot as FileDepot>::Layout>::supports(platform) {
                return <<$depot as FileDepot>::Layout>::addon_title(package);
            })+
            None
        }

        pub async fn locate(platform: &str, path: &Path, keys: &dyn KeyReader) -> Result<Self, Error> {
            $(if <<$depot as FileDepot>::Layout>::supports(platform) {
                return <$depot>::open(path, keys).await;
            })+
            Err(Error::Unsupported(platform.into()))
        }
    };
}

impl FileTitle {
    file_depots!(SwitchDepot);
}
