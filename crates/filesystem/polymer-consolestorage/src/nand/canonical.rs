use std::marker::PhantomData;
use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use uuid::Uuid;

use super::{NandCompletion, VirtualNand};
use crate::installable::Installation;
use crate::keys::{KeyReader, KeyRecord};
use crate::savegame::{DirectorySaveLayout, DirectorySaveRepo, Package};
use crate::structure::{StructureEntry, ensure_structure, require_structure};
use crate::{
    Error, MountableStorage, Permissions, SaveRepo, Storage, VersionedStorage, VolumeStorage,
};

#[async_trait]
pub trait NandLayout: Send + Sync + Sized + 'static {
    type SaveLayout: DirectorySaveLayout;

    const PLATFORM: &'static str;
    const DEFAULT_DEVICE: &'static str;
    const NAME: &'static str;
    const STRUCTURE: &'static [StructureEntry<'static>];
    const SCRATCH_DIRS: &'static [&'static str] = &[];

    fn supports(platform: &str) -> bool {
        platform == Self::PLATFORM
    }

    fn read_key_file(_path: &Path) -> Result<Option<Vec<KeyRecord>>, Error> {
        Ok(None)
    }

    fn permissions(path: &str) -> Permissions;

    fn is_minimal_complete(storage: &dyn Storage) -> bool {
        require_structure(storage, Self::STRUCTURE).is_ok()
    }

    fn addon_title(package: &Package) -> Option<String> {
        let _ = package;
        None
    }

    fn try_install<'a>(
        nand: &'a dyn VirtualNand,
        path: &Path,
        keys: &'a dyn KeyReader,
    ) -> Result<Installation<'a>, Error> {
        let _ = (nand, path, keys);
        Err(Error::Unsupported(
            "This NAND has no depot constructors".into(),
        ))
    }

    async fn compose_keys(
        storage: &Arc<dyn VolumeStorage>,
        keys: Arc<dyn KeyReader>,
    ) -> Result<Option<Arc<dyn MountableStorage>>, Error> {
        let _ = (storage, keys);
        Ok(None)
    }

    fn project(storage: Arc<dyn MountableStorage>) -> Result<Arc<dyn MountableStorage>, Error> {
        Ok(storage)
    }

    fn prepare_compose(storage: &dyn Storage, saves: Option<&dyn SaveRepo>) -> Result<(), Error> {
        let _ = (storage, saves);
        Ok(())
    }
}

pub struct CanonicalNand<L> {
    storage: Arc<dyn VolumeStorage>,
    platform: String,
    layout: PhantomData<fn() -> L>,
}

impl<L: NandLayout> CanonicalNand<L> {
    pub const PLATFORM: &'static str = L::PLATFORM;
    pub(crate) const DEFAULT_DEVICE: &'static str = L::DEFAULT_DEVICE;
    pub(crate) const STRUCTURE: &'static [StructureEntry<'static>] = L::STRUCTURE;

    pub fn supports(platform: &str) -> bool {
        L::supports(platform)
    }

    pub(crate) fn read_key_file(path: &Path) -> Result<Option<Vec<KeyRecord>>, Error> {
        L::read_key_file(path)
    }

    pub async fn create<St: VolumeStorage + 'static>(
        storage: St,
        id: Uuid,
        platform: &str,
        label: Option<String>,
    ) -> Result<Self, Error> {
        if !L::supports(platform) {
            return Err(Error::Unsupported(platform.to_owned()));
        }
        let storage: Arc<dyn VolumeStorage> = Arc::new(storage);
        ensure_structure(&*storage as &dyn Storage, L::STRUCTURE)?;
        storage.brand(id, platform, label.as_deref()).await?;
        Ok(Self {
            storage,
            platform: platform.to_owned(),
            layout: PhantomData,
        })
    }

    pub(crate) fn has_structure(storage: &dyn Storage) -> bool {
        require_structure(storage, L::STRUCTURE).is_ok()
    }

    pub async fn new_save_repo(
        storage: VersionedStorage,
        id: Uuid,
        label: Option<String>,
    ) -> Result<Arc<dyn SaveRepo>, Error> {
        DirectorySaveRepo::<L::SaveLayout>::create_default(storage, id, label).await
    }

    pub async fn open_save_repo(storage: VersionedStorage) -> Result<Arc<dyn SaveRepo>, Error> {
        DirectorySaveRepo::<L::SaveLayout>::open(storage).await
    }
}

#[async_trait]
impl<L: NandLayout> VirtualNand for CanonicalNand<L> {
    async fn new_empty<St: VolumeStorage + 'static>(
        storage: St,
        id: Uuid,
        label: Option<String>,
    ) -> Result<Self, Error> {
        Self::create(storage, id, L::PLATFORM, label).await
    }

    async fn open<St: VolumeStorage + 'static>(storage: St) -> Result<Self, Error> {
        let metadata = storage.require_volumeinfo().await?;
        if !L::supports(&metadata.platform) {
            return Err(Error::Unsupported(format!(
                "{} is not a {} volume",
                metadata.platform,
                L::NAME
            )));
        }
        Ok(Self {
            storage: Arc::new(storage),
            platform: metadata.platform,
            layout: PhantomData,
        })
    }

    fn root(&self) -> Arc<dyn VolumeStorage> {
        self.storage.clone()
    }

    fn try_install<'a>(
        &'a self,
        path: &Path,
        keys: &'a dyn KeyReader,
    ) -> Result<Installation<'a>, Error> {
        L::try_install(self, path, keys)
    }

    async fn compose(
        &self,
        saves: Option<Arc<dyn SaveRepo>>,
        keys: Arc<dyn KeyReader>,
    ) -> Result<Arc<dyn MountableStorage>, Error> {
        <dyn SaveRepo>::require::<DirectorySaveRepo<L::SaveLayout>>(saves.as_ref(), L::NAME)?;
        let keys = L::compose_keys(&self.storage, keys).await?;
        L::prepare_compose(&*self.storage, saves.as_deref())?;
        L::project(self.compose_standard(keys, saves, L::SCRATCH_DIRS)?)
    }

    fn platform(&self) -> &str {
        &self.platform
    }

    fn is_complete(&self, completion: NandCompletion) -> bool {
        match completion {
            NandCompletion::Minimal => L::is_minimal_complete(&*self.storage),
            NandCompletion::Full | NandCompletion::Verified => false,
        }
    }

    fn permissions(&self, path: &str) -> Permissions {
        L::permissions(path)
    }

    fn addon_title(&self, package: &Package) -> Option<String> {
        L::addon_title(package)
    }
}
