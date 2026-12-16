use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;
use std::sync::Arc;

use jiff::Timestamp;

use super::{
    CanonicalMemoryCard, HexName, SAVE_ROOT, SaveFile, SaveFileCodec, WriteBack, WriteBackEntry,
};
use crate::impls::DreamcastProductId;
use crate::savegame::{Package, SaveDepotId, SaveDescriptor};
use crate::savegroups::TARGET_CAPACITY_PERCENT;
use crate::{EntryKind, Error, Reconcile, Storage};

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
    fn projection_order(&self, primary: &HashSet<u64>) -> Vec<BackupFile> {
        let mut files = OwnedBackup::<F>::saves(self);
        files.sort_by_cached_key(|file| {
            (
                !primary.contains(&file.depot_id().0),
                std::cmp::Reverse(self.modified(file)),
            )
        });
        let mut names = HashSet::new();
        files.retain(|file| names.insert(file.name));
        files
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

impl<F: BackupFormat> SaveFileCodec for OwnedBackup<F> {
    type Save = BackupFile;

    const PLATFORM: &'static str = F::PLATFORM;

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
        let (title, description) = F::describe(&card.read_save(file)?)?;
        Ok(SaveDescriptor {
            id: file.depot_id(),
            title,
            description,
            timestamp: card.modified(file).unwrap_or_else(Timestamp::now),
            root_path: file.data_path(),
        })
    }

    fn save_blocks(bytes: &[u8]) -> Result<u64, Error> {
        Ok(F::blocks(bytes, 0)? as u64)
    }

    fn project(
        card: &CanonicalMemoryCard<Self>,
        primary: &[SaveDepotId],
    ) -> Result<(Vec<u8>, Vec<BackupFile>), Error> {
        let target_blocks = F::DATA_BLOCKS * TARGET_CAPACITY_PERCENT as usize / 100;
        let primary = primary.iter().map(|id| id.0).collect::<HashSet<_>>();
        let mut saves = Vec::new();
        let mut projected = Vec::new();
        let mut used = 0;
        for file in card.projection_order(&primary) {
            let save = card.read_save(&file)?;
            let blocks = F::blocks(&save, projected.len())?;
            let preferred = primary.contains(&file.depot_id().0);
            let limit = if preferred {
                F::DATA_BLOCKS
            } else {
                target_blocks
            };
            if used + blocks > limit {
                if preferred {
                    return Err(Error::Unsupported(format!(
                        "primary saves require more than {} {} backup RAM blocks",
                        F::DATA_BLOCKS,
                        F::NAME
                    )));
                }
                continue;
            }
            used += blocks;
            saves.push(save);
            projected.push(file);
        }
        Ok((F::image(&saves)?, projected))
    }

    fn reconcile(
        card: &CanonicalMemoryCard<Self>,
        primary: &[SaveDepotId],
    ) -> Result<Reconcile, Error> {
        let (_, projected) = Self::project(card, primary)?;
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
}
