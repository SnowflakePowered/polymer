mod raw;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use jiff::Timestamp;

use self::raw::{BackupRam, DATA_BLOCKS, FileHeader, NAME_SIZE, Save};
use crate::impls::{
    DreamcastProductId,
    memorycard::{
        CanonicalMemoryCard, HexName, RawMemoryCardImage, SAVE_ROOT, SaveFile, SaveFileCodec,
        WriteBack, WriteBackEntry,
    },
};
use crate::savegame::{Package, SaveDepotId, SaveDescriptor};
use crate::savegroups::TARGET_CAPACITY_PERCENT;
use crate::{EntryKind, Error, Reconcile, Storage};

const UNOWNED: &str = "_unowned";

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

impl From<raw::ParseError> for Error {
    fn from(error: raw::ParseError) -> Self {
        Self::MalformedMetadata {
            file: "Saturn backup RAM".to_owned(),
            reason: error.to_string(),
        }
    }
}

pub struct Saturn;

pub type SaturnBackupRam = CanonicalMemoryCard<Saturn>;

impl SaturnBackupRam {
    fn projection_order(&self, primary: &HashSet<u64>) -> Vec<BackupFile> {
        let mut files = Saturn::saves(self);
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

    fn reconcile(
        write_back: &WriteBack<[u8; NAME_SIZE]>,
        owners: &HashMap<[u8; NAME_SIZE], BackupFile>,
        owner: Option<DreamcastProductId>,
        image: &[u8],
    ) -> Result<(), Error> {
        let Ok(ram) = BackupRam::new(image, DATA_BLOCKS as u32) else {
            return Ok(());
        };
        let Ok(saves) = ram.lenient_saves() else {
            return Ok(());
        };
        let owner = owner.map_or_else(|| UNOWNED.to_owned(), |owner| owner.to_string());
        let entries = saves
            .into_iter()
            .map(|(name, save)| WriteBackEntry {
                identity: name,
                paths: vec![
                    owners
                        .get(&name)
                        .cloned()
                        .unwrap_or_else(|| BackupFile {
                            owner: owner.clone(),
                            name,
                        })
                        .data_path(),
                ],
                contents: save.map(|save| vec![save.canonical().into()]),
            })
            .collect::<Vec<_>>();
        write_back.pass(&entries)
    }
}

impl SaveFileCodec for Saturn {
    type Save = BackupFile;

    const PLATFORM: &'static str = "SEGA_SAT";

    const RAW_RECONCILE_NAME: &'static str = "saturn-backup-ram";

    const NAME: &'static str = "Saturn";

    const DEBUG_NAME: &'static str = "SaturnBackupRam";

    fn saves(card: &SaturnBackupRam) -> Vec<BackupFile> {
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
            .and_then(|serial| DreamcastProductId::new(serial.as_bytes()))
            .map_or(SaveDepotId(0), SaveDepotId::from)
    }

    fn describe_save(card: &SaturnBackupRam, file: &BackupFile) -> Result<SaveDescriptor, Error> {
        let payload = card.read_save(file)?;
        let save = Save::from_canonical(&payload)?;
        let name = FileHeader::text(&save.header().name);
        let comment = save.header().comment();
        Ok(SaveDescriptor {
            id: file.depot_id(),
            title: if comment.is_empty() {
                name.clone()
            } else {
                comment
            },
            description: name,
            timestamp: card.modified(file).unwrap_or_else(Timestamp::now),
            root_path: file.data_path(),
        })
    }

    fn save_blocks(bytes: &[u8]) -> Result<u64, Error> {
        Ok(Save::from_canonical(bytes)?.blocks() as u64)
    }

    fn project(
        card: &SaturnBackupRam,
        primary: &[SaveDepotId],
    ) -> Result<(Vec<u8>, Vec<BackupFile>), Error> {
        let target_blocks = DATA_BLOCKS * TARGET_CAPACITY_PERCENT as usize / 100;
        let primary = primary.iter().map(|id| id.0).collect::<HashSet<_>>();
        let mut ram = BackupRam::empty(DATA_BLOCKS as u32)?;
        let mut projected = Vec::new();
        let mut used = 0;
        for file in card.projection_order(&primary) {
            let payload = card.read_save(&file)?;
            let save = Save::from_canonical(&payload)?;
            let preferred = primary.contains(&file.depot_id().0);
            let limit = if preferred {
                DATA_BLOCKS
            } else {
                target_blocks
            };
            if used + save.blocks() > limit {
                if preferred {
                    return Err(Error::Unsupported(format!(
                        "primary saves require more than {DATA_BLOCKS} backup RAM blocks"
                    )));
                }
                continue;
            }
            used += save.blocks();
            ram.append_save(save)?;
            projected.push(file);
        }
        Ok((ram.into_owned(), projected))
    }

    fn reconcile(card: &SaturnBackupRam, primary: &[SaveDepotId]) -> Result<Reconcile, Error> {
        let (_, projected) = Self::project(card, primary)?;
        let owner = primary
            .first()
            .and_then(|id| DreamcastProductId::try_from(*id).ok());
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
            SaturnBackupRam::reconcile(&write_back, &owners, owner, bytes)
        }))
    }
}
