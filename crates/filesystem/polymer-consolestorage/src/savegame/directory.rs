use std::fmt;
use std::marker::PhantomData;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use uuid::Uuid;

use super::icons::SaveIcon;
use super::{
    Package, SaveBlobStream, SaveDepot, SaveDepotId, SaveDescriptor, SaveGameSink, SaveRemoval,
    SaveWatcher,
};
use crate::storage::VolumeOverlay;
use crate::{
    BoxFuture, EntryKind, Error, SaveRepo, SaveVersioning, Storage, VersionedStorage, VolumeStorage,
};

#[async_trait]
pub trait DirectorySaveLayout: Send + Sync + Sized + 'static {
    fn directory_view(
        storage: std::sync::Arc<dyn crate::MountableStorage>,
        _: &crate::DirectoryPaths,
    ) -> Result<crate::DirectoryView, crate::Error> {
        Ok(crate::DirectoryView {
            storage,
            paths: Default::default(),
        })
    }

    const PLATFORM: &'static str;
    const NAME: &'static str = Self::PLATFORM;
    const DEBUG_NAME: &'static str;
    const SETTLE: Duration = Duration::from_secs(2);
    const BLOCK_SIZE: Option<u64> = None;

    fn supports(platform: &str) -> bool {
        platform == Self::PLATFORM
    }

    async fn initialize(root: &VersionedStorage) -> Result<(), Error>;

    fn claims(root: &VersionedStorage, path: &str) -> bool;

    fn infer_save_depot(package: &Package) -> SaveDepotId;

    fn enumerate_saves(root: &VersionedStorage) -> Result<Vec<SaveDescriptor>, Error>;

    fn describe_saves(
        root: &VersionedStorage,
        ids: impl IntoIterator<Item = SaveDepotId>,
    ) -> Result<Vec<SaveDescriptor>, Error> {
        ids.into_iter()
            .map(|id| Self::describe_save(root, id))
            .collect()
    }

    fn remove_save_files(root: &VersionedStorage, removal: &SaveRemoval) -> Result<(), Error> {
        removal.remove(root)
    }

    fn export_roots(root: &VersionedStorage, id: SaveDepotId) -> Result<Vec<String>, Error>;

    fn describe_save(root: &VersionedStorage, id: SaveDepotId) -> Result<SaveDescriptor, Error>;

    fn read_save_icon(root: &VersionedStorage, id: SaveDepotId) -> Result<Option<SaveIcon>, Error> {
        let _ = (root, id);
        Ok(None)
    }

    async fn describe_launch(
        root: &VersionedStorage,
        package: &Package,
        path: &Path,
    ) -> Result<(), Error> {
        let _ = (root, package, path);
        Ok(())
    }

    async fn install_save(
        root: &VersionedStorage,
        transaction: crate::history::SaveTransaction<'_>,
        blobs: SaveBlobStream<'_>,
    ) -> Result<SaveDepotId, Error>;

    fn prepare_watch(root: &VersionedStorage, saves: &[SaveDepotId]) -> Result<(), Error> {
        let _ = (root, saves);
        Ok(())
    }
}

pub struct DirectorySaveRepo<L> {
    root: Arc<VersionedStorage>,
    layout: PhantomData<fn() -> L>,
}

impl<L: DirectorySaveLayout> fmt::Debug for DirectorySaveRepo<L> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct(L::DEBUG_NAME)
            .field("root", &self.root)
            .finish()
    }
}

impl<L: DirectorySaveLayout> DirectorySaveRepo<L> {
    pub async fn create_for_platform(
        storage: VersionedStorage,
        id: Uuid,
        platform: &str,
        label: Option<String>,
    ) -> Result<Arc<dyn SaveRepo>, Error> {
        if !L::supports(platform) {
            return Err(Error::Unsupported(platform.to_owned()));
        }
        let root = Arc::new(storage);
        L::initialize(root.as_ref()).await?;
        root.brand(id, platform, label.as_deref()).await?;
        Ok(Arc::new(Self {
            root,
            layout: PhantomData,
        }))
    }

    pub async fn create_default(
        storage: VersionedStorage,
        id: Uuid,
        label: Option<String>,
    ) -> Result<Arc<dyn SaveRepo>, Error> {
        Self::create_for_platform(storage, id, L::PLATFORM, label).await
    }

    pub async fn open(storage: VersionedStorage) -> Result<Arc<dyn SaveRepo>, Error> {
        let metadata = storage.require_volumeinfo().await?;
        if !L::supports(&metadata.platform) {
            return Err(Error::Unsupported(metadata.platform));
        }
        Ok(Arc::new(Self {
            root: Arc::new(storage),
            layout: PhantomData,
        }))
    }

    pub(crate) fn latest_mtime(root: &VersionedStorage, directories: &[String]) -> Timestamp {
        directories
            .iter()
            .filter_map(|directory| root.read_dir(directory, true).ok())
            .flatten()
            .filter(|entry| entry.metadata.kind == EntryKind::File)
            .map(|entry| entry.metadata.mtime)
            .max()
            .unwrap_or_else(Timestamp::now)
    }

    pub(crate) fn latest_mtime_required(
        root: &VersionedStorage,
        directory: &str,
    ) -> Result<Timestamp, Error> {
        Ok(root
            .read_dir(directory, true)?
            .filter(|entry| entry.metadata.kind == EntryKind::File)
            .map(|entry| entry.metadata.mtime)
            .max()
            .unwrap_or_else(Timestamp::now))
    }
}

impl<L: DirectorySaveLayout> VolumeOverlay for DirectorySaveRepo<L> {
    fn inner(&self) -> &dyn VolumeStorage {
        self.root.as_ref()
    }

    fn claims(&self, path: &str) -> bool {
        L::claims(self.root.as_ref(), path)
    }
}

#[async_trait]
impl<L: DirectorySaveLayout> SaveRepo for DirectorySaveRepo<L> {
    fn directory_view(
        &self,
        storage: std::sync::Arc<dyn crate::MountableStorage>,
        context: &crate::DirectoryPaths,
    ) -> Result<crate::DirectoryView, crate::Error> {
        L::directory_view(storage, context)
    }

    fn versioning(&self) -> &SaveVersioning {
        self.root.versioning()
    }

    fn read_save_icon(&self, id: SaveDepotId) -> Result<Option<SaveIcon>, Error> {
        L::read_save_icon(self.root.as_ref(), id)
    }

    async fn describe_launch(&self, package: &Package, path: &Path) -> Result<(), Error> {
        L::describe_launch(self.root.as_ref(), package, path).await
    }

    fn blocks(&self, id: SaveDepotId) -> Result<Option<u64>, Error> {
        let Some(block_size) = L::BLOCK_SIZE else {
            return Ok(None);
        };
        let bytes = self
            .export_save(&id)?
            .blobs
            .iter()
            .map(|blob| blob.bytes.len() as u64)
            .sum::<u64>();
        Ok(Some(bytes.div_ceil(block_size)))
    }
}

impl<L: DirectorySaveLayout> SaveGameSink for DirectorySaveRepo<L> {
    fn infer_save_depot(&self, package: &Package) -> SaveDepotId {
        L::infer_save_depot(package)
    }

    fn enumerate_saves(&self) -> Result<Vec<SaveDescriptor>, Error> {
        L::enumerate_saves(&self.root)
    }

    fn export_save(&self, id: &SaveDepotId) -> Result<SaveDepot, Error> {
        let roots = L::export_roots(self.root.as_ref(), *id)?;
        let save_descriptor = L::describe_save(self.root.as_ref(), *id)?;
        let blobs = self.root.export_tree(&roots)?;
        Ok(SaveDepot {
            save_descriptor,
            blobs,
        })
    }

    fn install_save<'a>(
        &'a self,
        transaction: crate::history::SaveTransaction<'a>,
        blobs: SaveBlobStream<'a>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>> {
        Box::pin(async move {
            let id = L::install_save(self.root.as_ref(), transaction, blobs).await?;
            L::describe_save(self.root.as_ref(), id)
        })
    }

    fn remove_save_files(&self, removal: &SaveRemoval) -> Result<(), Error> {
        L::remove_save_files(&self.root, removal)
    }

    fn watch_saves(&self, saves: &[SaveDepotId]) -> Result<SaveWatcher, Error> {
        L::prepare_watch(self.root.as_ref(), saves)?;
        let activity = self
            .root
            .watch()?
            .ok_or_else(|| Error::Unsupported(format!("{} cannot watch saves", L::NAME)))?;
        Ok(SaveWatcher::with_settle(
            saves.to_vec(),
            activity,
            L::SETTLE,
        ))
    }
}
