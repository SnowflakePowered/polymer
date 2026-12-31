use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;
use std::sync::Arc;

use jiff::Timestamp;

use super::{
    CanonicalMemoryCard, CardBudget, HexName, MemoryCardCodec, PackTier, SAVE_ROOT, SaveFile,
    WriteBack, WriteBackEntry,
};
use crate::impls::DreamcastProductId;
use crate::savegame::{Package, SaveBlob, SaveBlobStream, SaveDepotId, SaveDescriptor};
use crate::{BoxFuture, EntryKind, Error, Reconcile, Storage};

pub(crate) const NAME_SIZE: usize = 11;

const UNOWNED: &str = "_unowned";

pub(crate) type DecodedBackup = Vec<([u8; NAME_SIZE], Option<Vec<u8>>)>;

pub(crate) trait BackupFormat: Send + Sync + 'static {
    const PLATFORM: &'static str;

    const RAW_RECONCILE_NAME: &'static str;

    const NAME: &'static str;

    const DEBUG_NAME: &'static str;

    const DATA_BLOCKS: usize;

    fn owner(serial: &str) -> Option<DreamcastProductId>;

    fn blocks(save: &[u8], index: usize) -> Result<usize, Error>;

    fn describe(save: &[u8]) -> Result<(String, String), Error>;

    fn image(saves: &[Vec<u8>]) -> Result<Vec<u8>, Error>;

    fn decode(image: &[u8]) -> Option<DecodedBackup>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BackupFile {
    owner: String,
    name: [u8; NAME_SIZE],
}

impl BackupFile {
    fn from_path(owner: &str, file: &str) -> Option<Self> {
        if owner != UNOWNED && DreamcastProductId::new(owner.as_bytes()).is_none() {
            return None;
        }
        HexName::parse(file).map(|HexName(name)| Self {
            owner: owner.to_owned(),
            name,
        })
    }
}

impl SaveFile for BackupFile {
    fn from_data_path(path: &str) -> Option<Self> {
        let mut components = path.split('/');
        (components.next()? == SAVE_ROOT).then_some(())?;
        let save = Self::from_path(components.next()?, components.next()?)?;
        components.next().is_none().then_some(save)
    }

    fn data_path(&self) -> String {
        format!("{SAVE_ROOT}/{}/{}", self.owner, HexName(self.name))
    }

    fn depot_id(&self) -> SaveDepotId {
        DreamcastProductId::new(self.owner.as_bytes()).map_or_else(
            || {
                let hash = blake3::hash(&self.name);
                SaveDepotId(u64::from_le_bytes(hash.as_bytes()[..8].try_into().unwrap()))
            },
            SaveDepotId::from,
        )
    }
}

pub struct OwnedBackup<F>(PhantomData<fn() -> F>);

#[allow(private_bounds)]
impl<F: BackupFormat> CanonicalMemoryCard<OwnedBackup<F>> {
    fn project(&self, primary: &[SaveDepotId]) -> Result<(Vec<u8>, Vec<BackupFile>), Error> {
        let primary_ids: HashSet<u64> = primary.iter().map(|id| id.0).collect();
        let mut files = OwnedBackup::<F>::saves(self);
        files.sort_by_cached_key(|file| {
            (
                !primary_ids.contains(&file.depot_id().0),
                std::cmp::Reverse(self.modified(&file.data_path())),
            )
        });
        let mut names = HashSet::new();
        files.retain(|file| names.insert(file.name));
        let loaded = files
            .into_iter()
            .map(|file| Ok((file.clone(), self.read_file(&file.data_path())?)))
            .collect::<Result<Vec<_>, Error>>()?;
        let packed = CardBudget::new(F::DATA_BLOCKS, None).pack(
            loaded,
            |(file, _)| {
                if primary_ids.contains(&file.depot_id().0) {
                    PackTier::Required
                } else {
                    PackTier::Optional
                }
            },
            |(_, save), index| F::blocks(save, index),
            |_| {
                format!(
                    "primary saves require more than {} {} backup RAM blocks",
                    F::DATA_BLOCKS,
                    F::NAME
                )
            },
        )?;
        let (projected, saves): (Vec<_>, Vec<_>) = packed.into_iter().unzip();
        Ok((F::image(&saves)?, projected))
    }

    fn write_back(
        write_back: &WriteBack<[u8; NAME_SIZE]>,
        owners: &HashMap<[u8; NAME_SIZE], BackupFile>,
        owner: &str,
        image: &[u8],
    ) -> Result<(), Error> {
        let Some(saves) = F::decode(image) else {
            return Ok(());
        };
        let entries = saves
            .into_iter()
            .map(|(name, save)| WriteBackEntry {
                identity: name,
                paths: vec![
                    owners
                        .get(&name)
                        .cloned()
                        .unwrap_or_else(|| BackupFile {
                            owner: owner.to_owned(),
                            name,
                        })
                        .data_path(),
                ],
                contents: save.map(|save| vec![save.into()]),
            })
            .collect::<Vec<_>>();
        write_back.pass(&entries)
    }
}

impl<F: BackupFormat> MemoryCardCodec for OwnedBackup<F> {
    type Save = BackupFile;

    type Fingerprint = Vec<(u64, Option<(u64, Timestamp)>)>;

    const PLATFORM: &'static str = F::PLATFORM;
    const DEFAULT_DEVICE: &'static str = "backup";

    const RAW_RECONCILE_NAME: &'static str = F::RAW_RECONCILE_NAME;

    const NAME: &'static str = F::NAME;

    const DEBUG_NAME: &'static str = F::DEBUG_NAME;

    fn saves(card: &CanonicalMemoryCard<Self>) -> Vec<BackupFile> {
        let Ok(owners) = card.storage.read_dir(SAVE_ROOT, false) else {
            return Vec::new();
        };
        let mut files = owners
            .filter(|owner| owner.metadata.kind == EntryKind::Directory)
            .flat_map(|owner| {
                let path = format!("{SAVE_ROOT}/{}", owner.name);
                card.storage
                    .read_dir(&path, false)
                    .into_iter()
                    .flatten()
                    .filter(|entry| entry.metadata.kind == EntryKind::File)
                    .filter_map(|entry| BackupFile::from_path(&owner.name, &entry.name))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        files.sort_by(|left, right| (&left.owner, left.name).cmp(&(&right.owner, right.name)));
        files
    }

    fn depot_id(save: &BackupFile) -> SaveDepotId {
        save.depot_id()
    }

    fn infer_save_depot(package: &Package) -> SaveDepotId {
        package
            .serial()
            .and_then(F::owner)
            .map_or(SaveDepotId(0), SaveDepotId::from)
    }

    fn describe_save(
        card: &CanonicalMemoryCard<Self>,
        file: &BackupFile,
    ) -> Result<SaveDescriptor, Error> {
        let path = file.data_path();
        let (title, description) = F::describe(&card.read_file(&path)?)?;
        Ok(SaveDescriptor {
            id: file.depot_id(),
            title,
            description,
            timestamp: card.modified(&path).unwrap_or_else(Timestamp::now),
            root_path: path,
        })
    }

    fn blocks(
        card: &CanonicalMemoryCard<Self>,
        saves: &[BackupFile],
    ) -> Result<Option<u64>, Error> {
        let mut total = 0u64;
        for file in saves {
            total += F::blocks(&card.read_file(&file.data_path())?, 0)? as u64;
        }
        Ok(Some(total))
    }

    fn blobs(card: &CanonicalMemoryCard<Self>, save: BackupFile) -> Result<Vec<SaveBlob>, Error> {
        card.single_file_blobs(save.data_path())
    }

    fn snapshot(card: &CanonicalMemoryCard<Self>, saves: &[SaveDepotId]) -> Self::Fingerprint {
        card.snapshot_paths(saves, SaveFile::data_path, |save| save.depot_id().0)
    }

    fn install_save<'a>(
        card: &'a CanonicalMemoryCard<Self>,
        _: crate::history::SaveTransaction<'a>,
        blobs: SaveBlobStream<'a>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>> {
        card.install_save_file(blobs, |bytes| Ok(F::blocks(bytes, 0)? as u64))
    }

    fn reconcile(
        card: &CanonicalMemoryCard<Self>,
        primary: &[SaveDepotId],
    ) -> Result<Reconcile, Error> {
        let (_, projected) = card.project(primary)?;
        let owner = primary
            .first()
            .and_then(|id| DreamcastProductId::try_from(*id).ok())
            .map_or_else(|| UNOWNED.to_owned(), |owner| owner.to_string());
        let write_back = WriteBack::new(
            card.storage.clone(),
            projected
                .iter()
                .map(|file| (file.name, vec![file.data_path()])),
        );
        let owners = projected
            .into_iter()
            .map(|file| (file.name, file))
            .collect::<HashMap<_, _>>();
        Ok(Arc::new(move |bytes| {
            CanonicalMemoryCard::<Self>::write_back(&write_back, &owners, &owner, bytes)
        }))
    }

    fn raw_image(
        card: &CanonicalMemoryCard<Self>,
        primary: &[SaveDepotId],
    ) -> Result<Vec<u8>, Error> {
        Ok(card.project(primary)?.0)
    }
}
