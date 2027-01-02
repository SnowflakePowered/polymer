use super::{Depot, DepotType};
use crate::{
    Error,
    impls::nsw::{SwitchDepot, SwitchLayout},
    keys::KeyReader,
    nand::NandLayout,
    savegame::Package,
};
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
pub trait FileDepot: Depot + Send + 'static {
    fn extension(path: &Path) -> Result<&str, Error>;

    async fn load(path: &Path, context: Self::Context) -> Result<Self, Error>
    where
        Self::Context: Send + 'static,
    {
        let path = path.to_owned();
        tokio::task::spawn_blocking(move || Self::open(&path, context))
            .await
            .map_err(|e| Error::malformed("file depot", e.to_string()))?
    }
}

pub struct ModFile {
    pub digest: blake3::Hash,
    pub size: u64,
}

impl Depot for ModFile {
    type Context = ();

    fn open(path: &Path, _: ()) -> Result<Self, Error> {
        let file = std::fs::File::open(path).map_err(|e| Error::io(path, e))?;
        let meta = file.metadata().map_err(|e| Error::io(path, e))?;
        if !meta.is_file() || meta.len() == 0 {
            return Err(Error::malformed("mod file", "expected a nonempty file"));
        }
        let mut hash = blake3::Hasher::new();
        hash.update_reader(file).map_err(|e| Error::io(path, e))?;
        Ok(Self {
            digest: hash.finalize(),
            size: meta.len(),
        })
    }
}

impl FileDepot for ModFile {
    fn extension(path: &Path) -> Result<&str, Error> {
        path.extension()
            .and_then(|s| s.to_str())
            .ok_or_else(|| Error::malformed("mod file", "missing extension"))
    }
}

macro_rules! file_depots {
    ($($depot:ty => $layout:ty),+ $(,)?) => {
        pub fn supports(platform: &str) -> bool {
            $(<$layout>::supports(platform))||+
        }

        pub fn extension<'a>(platform: &str, path: &'a Path) -> Result<Option<&'a str>, Error> {
            $(if <$layout>::supports(platform) {
                return <$depot>::extension(path).map(Some);
            })+
            Ok(None)
        }

        pub fn addon_title(platform: &str, package: &Package) -> Option<String> {
            $(if <$layout>::supports(platform) {
                return <$layout>::addon_title(package);
            })+
            None
        }

        pub async fn locate(platform: &str, path: &Path, keys: &dyn KeyReader) -> Result<Self, Error> {
            $(if <$layout>::supports(platform) {
                let context = <$depot>::context(path, keys).await?;
                return <$depot>::load(path, context).await.map(Into::into);
            })+
            Err(Error::Unsupported(platform.into()))
        }
    };
}

impl FileTitle {
    file_depots!(SwitchDepot => SwitchLayout);
}
