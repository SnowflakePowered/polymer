use std::collections::HashSet;
use std::fmt;
use std::hash::Hash;
use std::marker::PhantomData;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use jiff::Timestamp;
use uuid::Uuid;

use super::{RawMemoryCardImage, SaveFile, WriteBack, WriteBackEntry};
use crate::savegame::icons::SaveIcon;
use crate::savegame::{
    Package, SaveBlob, SaveBlobStream, SaveDepot, SaveDepotId, SaveDescriptor, SaveGameSink,
    SaveWatcher,
};
use crate::storage::VolumeOverlay;
use crate::{
    BoxFuture, Error, FolderCodec, MemoryCard, MemoryCardSession, MemoryCardView, Reconcile,
    SaveRepo, SaveVersioning, Storage, VersionedStorage, VolumeStorage,
};

pub(crate) const SAVE_ROOT: &str = "card";

pub(crate) trait MemoryCardCodec: Send + Sync + Sized + 'static {
    type Save;

    type Fingerprint: Eq + Send + 'static;

    const PLATFORM: &'static str;
    const DEFAULT_DEVICE: &'static str;

    const RAW_RECONCILE_NAME: &'static str;

    const NAME: &'static str;

    const DEBUG_NAME: &'static str;

    const SETTLE: Duration = Duration::from_millis(50);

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
    ) -> Result<Option<SaveIcon>, Error> {
        let _ = (card, save);
        Ok(None)
    }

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
        transaction: crate::history::SaveTransaction<'a>,
        blobs: SaveBlobStream<'a>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>>;

    fn reconcile(
        card: &CanonicalMemoryCard<Self>,
        primary: &[SaveDepotId],
    ) -> Result<Reconcile, Error>;

    fn codec_view(
        card: &CanonicalMemoryCard<Self>,
        primary: &[SaveDepotId],
        codec: Arc<dyn FolderCodec>,
    ) -> Result<MemoryCardView, Error> {
        let _ = (card, primary, codec);
        Err(Error::Unsupported(format!(
            "{} memory cards do not support plugin codecs",
            Self::NAME
        )))
    }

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
    pub(crate) const DEFAULT_DEVICE: &'static str = C::DEFAULT_DEVICE;

    pub fn session(self: Arc<Self>, primary: Vec<SaveDepotId>) -> Arc<dyn MemoryCardSession> {
        Arc::new(CanonicalCardSession {
            card: self,
            primary,
        })
    }

    pub fn raw_view(&self, primary: &[SaveDepotId]) -> Result<MemoryCardView, Error> {
        let image = self.raw_image(primary)?;
        let storage =
            crate::impls::memorycard::MemoryCardStorage::new(self.clone(), primary, image)?;
        MemoryCardView::new(
            Arc::new(crate::ReconcileStorage::new(
                storage,
                C::RAW_RECONCILE_NAME,
            )?),
            "",
        )
    }

    pub fn view(
        &self,
        primary: &[SaveDepotId],
        codec: Option<Arc<dyn FolderCodec>>,
    ) -> Result<MemoryCardView, Error> {
        match codec {
            Some(codec) => C::codec_view(self, primary, codec),
            None => self.raw_view(primary),
        }
    }

    pub fn raw_image(&self, primary: &[SaveDepotId]) -> Result<Vec<u8>, Error> {
        C::raw_image(self, primary)
    }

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
        let identity = storage.require_platform(C::PLATFORM).await?;
        storage.create_dir_all(SAVE_ROOT)?;
        Ok(Self {
            storage,
            id: identity.id,
            codec: PhantomData,
        })
    }

    pub(crate) fn read_file(&self, path: &str) -> Result<Vec<u8>, Error> {
        self.storage.read_bytes(path)
    }

    pub(crate) fn modified(&self, path: &str) -> Option<Timestamp> {
        self.storage
            .metadata(path)
            .ok()
            .map(|metadata| metadata.mtime)
    }

    pub(crate) fn file_metadata(&self, path: &str) -> Option<(u64, Timestamp)> {
        self.storage
            .metadata(path)
            .ok()
            .map(|metadata| (metadata.len, metadata.mtime))
    }

    pub(crate) fn single_file_blobs(&self, path: String) -> Result<Vec<SaveBlob>, Error> {
        let bytes = self.read_file(&path)?;
        Ok(vec![SaveBlob {
            target_path: PathBuf::from(path),
            blake3: *blake3::hash(&bytes).as_bytes(),
            bytes,
        }])
    }

    pub(crate) fn snapshot_paths<K>(
        &self,
        saves: &[SaveDepotId],
        path: impl Fn(&C::Save) -> String,
        key: impl Fn(&C::Save) -> K,
    ) -> Vec<(K, Option<(u64, Timestamp)>)> {
        let ids = saves.iter().map(|id| id.0).collect::<HashSet<_>>();
        C::saves(self)
            .into_iter()
            .filter(|save| ids.is_empty() || ids.contains(&C::depot_id(save).0))
            .map(|save| {
                let metadata = self.file_metadata(&path(&save));
                (key(&save), metadata)
            })
            .collect()
    }

    pub(crate) fn install_single_file<'a, F>(
        &'a self,
        mut blobs: SaveBlobStream<'a>,
        parse: F,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>>
    where
        F: Fn(&str, &[u8]) -> Result<(C::Save, String), Error> + Send + 'a,
        C::Save: Send + 'a,
    {
        Box::pin(async move {
            let mut representative = None::<C::Save>;
            while let Some(blob) = blobs.next().await {
                if *blake3::hash(&blob.bytes).as_bytes() != blob.blake3 {
                    return Err(Error::IntegrityMatchFailed {
                        failed: blob.target_path.to_string_lossy().into_owned(),
                    });
                }
                let target = blob.target_path.to_string_lossy().replace('\\', "/");
                let (save, path) = parse(&target, &blob.bytes)?;
                if representative
                    .as_ref()
                    .is_some_and(|first| C::depot_id(first) != C::depot_id(&save))
                {
                    return Err(Error::Unsupported(format!(
                        "a {} save install may contain only one depot",
                        C::NAME
                    )));
                }
                self.storage
                    .install_verified_blob(blob.bytes, blob.blake3, &path)
                    .await?;
                representative.get_or_insert(save);
            }
            let save = representative.ok_or(Error::InstallIncomplete)?;
            C::describe_save(self, &save)
        })
    }

    pub(crate) fn install_save_file<'a>(
        &'a self,
        blobs: SaveBlobStream<'a>,
        validate: fn(&[u8]) -> Result<u64, Error>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>>
    where
        C::Save: SaveFile + 'a,
    {
        self.install_single_file(blobs, move |target, bytes| {
            let save = C::Save::from_data_path(target)
                .ok_or_else(|| Error::InvalidPath(target.to_owned()))?;
            validate(bytes)?;
            let path = save.data_path();
            Ok((save, path))
        })
    }

    pub(crate) fn reconcile_raw<'a, I, F>(
        write_back: &WriteBack<I>,
        image: &'a [u8],
        blocks: u32,
        mut entry: impl for<'b> FnMut(I, Option<F::Save<'b>>) -> WriteBackEntry<'static, I>,
    ) -> Result<(), Error>
    where
        I: Eq + Hash + Clone,
        F: RawMemoryCardImage<'a, Identity = I> + 'a,
    {
        let Ok(card) = F::new(image, blocks) else {
            return Ok(());
        };
        let Ok(saves) = card.lenient_saves() else {
            return Ok(());
        };
        let entries = saves
            .into_iter()
            .map(|(identity, save)| entry(identity, save))
            .collect::<Vec<_>>();
        write_back.pass(&entries)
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
    fn prepare(
        self: Arc<Self>,
        package: Option<&Package>,
        _: PathBuf,
        layers: &[crate::nand::ModLayer],
    ) -> std::io::Result<Arc<dyn MemoryCardSession>> {
        if !layers.is_empty() {
            return Err(std::io::Error::other(
                "memory card does not support filesystem layers",
            ));
        }
        let package = package
            .filter(|p| p.serial().is_some())
            .ok_or_else(|| std::io::Error::other("memory card requires a product ID"))?;
        let primary = self.infer_save_depot(package);
        Ok(self.session(vec![primary]))
    }
}

struct CanonicalCardSession<C: MemoryCardCodec> {
    card: Arc<CanonicalMemoryCard<C>>,
    primary: Vec<SaveDepotId>,
}

impl<C: MemoryCardCodec> MemoryCardSession for CanonicalCardSession<C> {
    fn view(&self, codec: Option<Arc<dyn FolderCodec>>) -> Result<MemoryCardView, Error> {
        self.card.view(&self.primary, codec)
    }
}

impl<C: MemoryCardCodec> SaveGameSink for CanonicalMemoryCard<C> {
    fn infer_save_depot(&self, package: &Package) -> SaveDepotId {
        C::infer_save_depot(package)
    }

    fn enumerate_saves(&self) -> Result<Vec<SaveDescriptor>, Error> {
        let mut seen = HashSet::new();
        C::saves(self)
            .into_iter()
            .filter(|save| seen.insert(C::depot_id(save).0))
            .map(|save| C::describe_save(self, &save))
            .collect()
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
        transaction: crate::history::SaveTransaction<'a>,
        blobs: crate::savegame::SaveBlobStream<'a>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>> {
        C::install_save(self, transaction, blobs)
    }

    fn remove_save_files(&self, removal: &crate::savegame::SaveRemoval) -> Result<(), Error> {
        removal.remove(self.storage.as_ref())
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
