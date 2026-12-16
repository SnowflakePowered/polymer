mod raw;

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use jiff::Timestamp;

use self::raw::{BackupRam, DATA_BLOCKS, FileHeader, NAME_SIZE, Save};
use crate::impls::{
    DreamcastProductId,
    memorycard::{
        CanonicalMemoryCard, MemoryCardCodec, RawMemoryCardImage, SAVE_ROOT, WriteBack,
        WriteBackEntry,
    },
};
use crate::savegame::{
    Package, SaveBlob, SaveBlobStream, SaveDepotId, SaveDescriptor, icons::SaveIcon,
};
use crate::savegroups::TARGET_CAPACITY_PERCENT;
use crate::{BoxFuture, EntryKind, Error, MemoryCard, MemoryCardView, Reconcile, Storage};

const UNOWNED: &str = "_unowned";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BackupFile {
    owner: String,
    name: [u8; NAME_SIZE],
}

impl BackupFile {
    fn from_path(owner: &str, file: &str) -> Option<Self> {
        if file.len() != NAME_SIZE * 2
            || (owner != UNOWNED && DreamcastProductId::new(owner.as_bytes()).is_none())
        {
            return None;
        }
        let mut name = [0; NAME_SIZE];
        for (byte, digits) in name.iter_mut().zip(file.as_bytes().chunks_exact(2)) {
            *byte = u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?;
        }
        Some(Self {
            owner: owner.to_owned(),
            name,
        })
    }

    fn from_data_path(path: &str) -> Option<Self> {
        let mut components = path.split('/');
        (components.next()? == SAVE_ROOT).then_some(())?;
        let save = Self::from_path(components.next()?, components.next()?)?;
        components.next().is_none().then_some(save)
    }

    fn owned_by(owner: Option<DreamcastProductId>, name: [u8; NAME_SIZE]) -> Self {
        Self {
            owner: owner.map_or_else(|| UNOWNED.to_owned(), |owner| owner.to_string()),
            name,
        }
    }

    fn data_path(&self) -> String {
        let name = self
            .name
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        format!("{SAVE_ROOT}/{}/{name}", self.owner)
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
    fn read_payload(&self, file: &BackupFile) -> Result<Vec<u8>, Error> {
        self.read_file(&file.data_path())
    }

    fn modified(&self, file: &BackupFile) -> Option<Timestamp> {
        self.storage
            .metadata(&file.data_path())
            .ok()
            .map(|metadata| metadata.mtime)
    }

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

    fn project(&self, primary: &[SaveDepotId]) -> Result<(Vec<u8>, Vec<BackupFile>), Error> {
        let target_blocks = DATA_BLOCKS * TARGET_CAPACITY_PERCENT as usize / 100;
        let primary = primary.iter().map(|id| id.0).collect::<HashSet<_>>();
        let mut ram = BackupRam::empty(DATA_BLOCKS as u32)?;
        let mut projected = Vec::new();
        let mut used = 0;
        for file in self.projection_order(&primary) {
            let payload = self.read_payload(&file)?;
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
        let entries = saves
            .into_iter()
            .map(|(name, save)| WriteBackEntry {
                identity: name,
                paths: vec![
                    owners
                        .get(&name)
                        .cloned()
                        .unwrap_or_else(|| BackupFile::owned_by(owner, name))
                        .data_path(),
                ],
                contents: save.map(|save| vec![save.canonical().into()]),
            })
            .collect::<Vec<_>>();
        write_back.pass(&entries)
    }
}

impl MemoryCardCodec for Saturn {
    type Save = BackupFile;

    type Fingerprint = Vec<(u64, Option<(u64, Timestamp)>)>;

    const PLATFORM: &'static str = "SEGA_SAT";

    const RAW_RECONCILE_NAME: &'static str = "saturn-backup-ram";

    const NAME: &'static str = "Saturn";

    const DEBUG_NAME: &'static str = "SaturnBackupRam";

    const SETTLE: Duration = Duration::from_millis(50);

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

    fn depot_id(file: &BackupFile) -> SaveDepotId {
        file.depot_id()
    }

    fn infer_save_depot(package: &Package) -> SaveDepotId {
        package
            .serial()
            .and_then(|serial| DreamcastProductId::new(serial.as_bytes()))
            .map_or(SaveDepotId(0), SaveDepotId::from)
    }

    fn describe_save(card: &SaturnBackupRam, file: &BackupFile) -> Result<SaveDescriptor, Error> {
        let payload = card.read_payload(file)?;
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

    fn read_icon(_card: &SaturnBackupRam, _file: &BackupFile) -> Result<Option<SaveIcon>, Error> {
        Ok(None)
    }

    fn blocks(card: &SaturnBackupRam, files: &[BackupFile]) -> Result<Option<u64>, Error> {
        let mut blocks = 0;
        for file in files {
            blocks += Save::from_canonical(&card.read_payload(file)?)?.blocks() as u64;
        }
        Ok(Some(blocks))
    }

    fn blobs(card: &SaturnBackupRam, file: BackupFile) -> Result<Vec<SaveBlob>, Error> {
        let bytes = card.read_payload(&file)?;
        Ok(vec![SaveBlob {
            target_path: PathBuf::from(file.data_path()),
            blake3: *blake3::hash(&bytes).as_bytes(),
            bytes,
        }])
    }

    fn snapshot(card: &SaturnBackupRam, saves: &[SaveDepotId]) -> Self::Fingerprint {
        let ids = saves.iter().map(|id| id.0).collect::<HashSet<_>>();
        Self::saves(card)
            .into_iter()
            .filter(|file| ids.is_empty() || ids.contains(&file.depot_id().0))
            .map(|file| {
                let metadata = card
                    .storage
                    .metadata(&file.data_path())
                    .ok()
                    .map(|metadata| (metadata.len, metadata.mtime));
                (file.depot_id().0, metadata)
            })
            .collect()
    }

    fn install_save<'a>(
        card: &'a SaturnBackupRam,
        blobs: SaveBlobStream<'a>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>> {
        Box::pin(async move {
            let mut blobs = blobs;
            let mut representative = None::<BackupFile>;
            while let Some(blob) = blobs.next().await {
                let target = blob.target_path.to_string_lossy().replace('\\', "/");
                let file = BackupFile::from_data_path(&target)
                    .ok_or_else(|| Error::InvalidPath(target.clone()))?;
                if representative
                    .as_ref()
                    .is_some_and(|first| first.depot_id() != file.depot_id())
                {
                    return Err(Error::Unsupported(
                        "a Saturn save install may contain only one depot".to_owned(),
                    ));
                }
                Save::from_canonical(&blob.bytes)?;
                let written = card
                    .storage
                    .install_file(Box::new(Cursor::new(blob.bytes)), &file.data_path())
                    .await?;
                if written.blake3 != blob.blake3 {
                    return Err(Error::IntegrityMatchFailed { failed: target });
                }
                representative.get_or_insert(file);
            }
            let file = representative.ok_or(Error::InstallIncomplete)?;
            Self::describe_save(card, &file)
        })
    }

    fn reconcile(card: &SaturnBackupRam, primary: &[SaveDepotId]) -> Result<Reconcile, Error> {
        let (_, projected) = card.project(primary)?;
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

    fn view(
        card: &SaturnBackupRam,
        primary: &[SaveDepotId],
        format: &str,
    ) -> Result<MemoryCardView, Error> {
        if format != "raw" {
            return Err(Error::Unsupported(format!(
                "Saturn backup RAM does not support the '{format}' format"
            )));
        }
        card.raw_view(primary)
    }

    fn raw_image(card: &SaturnBackupRam, primary: &[SaveDepotId]) -> Result<Vec<u8>, Error> {
        Ok(card.project(primary)?.0)
    }
}
