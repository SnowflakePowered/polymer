use std::collections::HashSet;
use std::fmt;
use std::io::Read;
use std::marker::PhantomData;
use std::sync::Arc;
use std::time::Duration;

use uuid::Uuid;

use crate::savegame::icons::SaveIcon;
use crate::savegame::{
    Package, SaveBlob, SaveBlobStream, SaveDepot, SaveDepotId, SaveDescriptor, SaveDescriptors,
    SaveGameSink, SaveWatcher,
};
use crate::storage::VolumeOverlay;
use crate::{
    BoxFuture, Error, MemoryCard, MemoryCardView, Reconcile, SaveRepo, SaveVersioning, Storage,
    VersionedStorage, VolumeStorage,
};

pub(crate) const SAVE_ROOT: &str = "card";

pub(crate) trait MemoryCardCodec: Send + Sync + Sized + 'static {
    type Save;

    type Fingerprint: Eq + Send + 'static;

    const PLATFORM: &'static str;

    const RAW_RECONCILE_NAME: &'static str;

    const NAME: &'static str;

    const DEBUG_NAME: &'static str;

    const SETTLE: Duration;

    fn saves(card: &CanonicalMemoryCard<Self>) -> Vec<Self::Save>;

    fn depot_id(save: &Self::Save) -> SaveDepotId;

    fn infer_save_depot(package: &Package) -> SaveDepotId;

    fn describe_save(
        card: &CanonicalMemoryCard<Self>,
        save: &Self::Save,
    ) -> Result<SaveDescriptor, Error>;

    fn read_icon(
        card: &CanonicalMemoryCard<Self>,
        save: &Self::Save,
    ) -> Result<Option<SaveIcon>, Error>;

    fn blocks(
        card: &CanonicalMemoryCard<Self>,
        saves: &[Self::Save],
    ) -> Result<Option<u64>, Error> {
        let _ = (card, saves);
        Ok(None)
    }

    fn blobs(card: &CanonicalMemoryCard<Self>, save: Self::Save) -> Result<Vec<SaveBlob>, Error>;

    fn snapshot(card: &CanonicalMemoryCard<Self>, saves: &[SaveDepotId]) -> Self::Fingerprint;

    fn install_save<'a>(
        card: &'a CanonicalMemoryCard<Self>,
        blobs: SaveBlobStream<'a>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>>;

    fn reconcile(
        card: &CanonicalMemoryCard<Self>,
        primary: &[SaveDepotId],
    ) -> Result<Reconcile, Error>;

    fn view(
        card: &CanonicalMemoryCard<Self>,
        primary: &[SaveDepotId],
        format: &str,
    ) -> Result<MemoryCardView, Error>;

    fn raw_image(
        card: &CanonicalMemoryCard<Self>,
        primary: &[SaveDepotId],
    ) -> Result<Vec<u8>, Error>;
}

pub struct CanonicalMemoryCard<C> {
    pub(crate) storage: Arc<VersionedStorage>,
    pub(crate) id: Uuid,
    codec: PhantomData<fn() -> C>,
}

impl<C> Clone for CanonicalMemoryCard<C> {
    fn clone(&self) -> Self {
        Self {
            storage: self.storage.clone(),
            id: self.id,
            codec: PhantomData,
        }
    }
}

#[allow(private_bounds)]
impl<C: MemoryCardCodec> CanonicalMemoryCard<C> {
    pub const PLATFORM: &'static str = C::PLATFORM;

    pub async fn new_empty(
        storage: VersionedStorage,
        id: Uuid,
        label: Option<String>,
    ) -> Result<Self, Error> {
        let storage = Arc::new(storage);
        storage.create_dir_all(SAVE_ROOT)?;
        storage.brand(id, C::PLATFORM, label.as_deref()).await?;
        Ok(Self {
            storage,
            id,
            codec: PhantomData,
        })
    }

    pub async fn open(storage: VersionedStorage) -> Result<Self, Error> {
        let storage = Arc::new(storage);
        let identity = storage.volumeinfo().await?.ok_or(Error::UnclaimedNand)?;
        if identity.platform != C::PLATFORM {
            return Err(Error::Unsupported(format!(
                "`{storage:?}` is a {} volume",
                identity.platform
            )));
        }
        storage.create_dir_all(SAVE_ROOT)?;
        Ok(Self {
            storage,
            id: identity.id,
            codec: PhantomData,
        })
    }

    pub(crate) fn read_file(&self, path: &str) -> Result<Vec<u8>, Error> {
        let mut bytes = Vec::new();
        self.storage
            .open_read(path)?
            .read_to_end(&mut bytes)
            .map_err(|source| Error::Io {
                path: path.to_owned(),
                source,
            })?;
        Ok(bytes)
    }

    fn saves_in_depot(&self, id: SaveDepotId) -> Vec<C::Save> {
        C::saves(self)
            .into_iter()
            .filter(|save| C::depot_id(save) == id)
            .collect()
    }
}

impl<C: MemoryCardCodec> VolumeOverlay for CanonicalMemoryCard<C> {
    fn inner(&self) -> &dyn VolumeStorage {
        self.storage.as_ref()
    }
}

impl<C: MemoryCardCodec> fmt::Debug for CanonicalMemoryCard<C> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct(C::DEBUG_NAME)
            .field("storage", &self.storage)
            .finish()
    }
}

#[async_trait::async_trait]
impl<C: MemoryCardCodec> SaveRepo for CanonicalMemoryCard<C> {
    fn versioning(&self) -> &SaveVersioning {
        self.storage.versioning()
    }

    fn read_save_icon(&self, id: SaveDepotId) -> Result<Option<SaveIcon>, Error> {
        let Some(save) = self.saves_in_depot(id).into_iter().next() else {
            return Ok(None);
        };
        C::read_icon(self, &save)
    }

    fn blocks(&self, id: SaveDepotId) -> Result<Option<u64>, Error> {
        C::blocks(self, &self.saves_in_depot(id))
    }
}

impl<C: MemoryCardCodec> MemoryCard for CanonicalMemoryCard<C> {
    const RAW_RECONCILE_NAME: &'static str = C::RAW_RECONCILE_NAME;

    fn storage(&self) -> &dyn Storage {
        self.storage.as_ref()
    }

    fn reconcile(&self, primary: &[SaveDepotId]) -> Result<Reconcile, Error> {
        C::reconcile(self, primary)
    }

    fn view(&self, primary: &[SaveDepotId], format: &str) -> Result<MemoryCardView, Error> {
        C::view(self, primary, format)
    }

    fn raw_image(&self, primary: &[SaveDepotId]) -> Result<Vec<u8>, Error> {
        C::raw_image(self, primary)
    }
}

impl<C: MemoryCardCodec> SaveGameSink for CanonicalMemoryCard<C> {
    fn infer_save_depot(&self, package: &Package) -> SaveDepotId {
        C::infer_save_depot(package)
    }

    fn enumerate_saves(&self) -> SaveDescriptors<'_> {
        let mut seen = HashSet::new();
        Box::new(
            C::saves(self)
                .into_iter()
                .filter(|save| seen.insert(C::depot_id(save).0))
                .filter_map(|save| C::describe_save(self, &save).ok())
                .collect::<Vec<_>>()
                .into_iter(),
        )
    }

    fn export_save(&self, id: &SaveDepotId) -> Result<SaveDepot, Error> {
        let saves = self.saves_in_depot(*id);
        let representative = saves
            .first()
            .ok_or_else(|| Error::InvalidPath(format!("unknown save depot {:016x}", id.0)))?;
        let save_descriptor = C::describe_save(self, representative)?;
        let mut blobs = Vec::with_capacity(saves.len());
        for save in saves {
            blobs.extend(C::blobs(self, save)?);
        }
        Ok(SaveDepot {
            save_descriptor,
            blobs,
        })
    }

    fn install_save<'a>(
        &'a self,
        blobs: SaveBlobStream<'a>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>> {
        C::install_save(self, blobs)
    }

    fn watch_saves(&self, saves: &[SaveDepotId]) -> Result<SaveWatcher, Error> {
        let activity = self
            .storage
            .watch()?
            .ok_or_else(|| Error::Unsupported(format!("{} storage cannot watch saves", C::NAME)))?;
        let card = self.clone();
        let selected = saves.to_vec();
        Ok(SaveWatcher::with_fingerprint(
            selected.clone(),
            activity,
            C::SETTLE,
            move || C::snapshot(&card, &selected),
        ))
    }
}
