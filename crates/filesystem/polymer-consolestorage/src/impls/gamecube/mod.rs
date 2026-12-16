pub mod gci;
mod raw;

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use jiff::Timestamp;
use zerocopy::FromBytes;

use self::gci::{GciDirent, Region, Save};
use crate::impls::GameCubeDiscId;
use crate::impls::memorycard::{
    CanonicalMemoryCard, FolderCodecStorage, MemoryCardCodec, RawMemoryCardImage, SAVE_ROOT,
    WriteBack, WriteBackEntry,
};
use crate::savegame::{
    Package, SaveBlob, SaveBlobStream, SaveDepotId, SaveDescriptor, icons::IconSave,
    icons::SaveIcon,
};
use crate::savegroups::TARGET_CAPACITY_PERCENT;
use crate::{
    BoxFuture, EntryKind, Error, FolderBuild, FolderCodec, FolderFiles, FolderSave,
    GameCubeFolderSave, MemoryCardView, Reconcile, Storage,
};

pub struct GameCube;

pub type GameCubeMemoryCard = CanonicalMemoryCard<GameCube>;

impl GameCubeMemoryCard {
    fn projection_region(primary: &[SaveDepotId]) -> Result<Region, Error> {
        let mut region = None;
        for id in primary {
            let code = GameCubeDiscId::try_from(*id).map_err(|_| {
                Error::Unsupported("a GameCube primary must be a GameCube product code".to_owned())
            })?;
            let candidate = Region::from_country_code(code.as_bytes()[3]);
            if region.is_some_and(|region| region != candidate) {
                return Err(Error::Unsupported(
                    "a GameCube projection cannot mix primary regions".to_owned(),
                ));
            }
            region = Some(candidate);
        }
        region.ok_or_else(|| {
            Error::Unsupported("a GameCube projection requires a primary game".to_owned())
        })
    }

    fn project(&self, primary: &[SaveDepotId]) -> Result<(Region, Vec<Save<'static>>), Error> {
        let region = Self::projection_region(primary)?;
        // A GameCube disc's number is separate from its six-byte product code. All
        // saves belonging to every disc of the primary title therefore share the
        // same depot ID and are required together.
        let required_ids = primary.iter().map(|id| id.0).collect::<HashSet<_>>();
        let mut candidates = GameCube::saves(self)
            .into_iter()
            // A raw card has one text encoding, so optional fill must never pull
            // saves from a different region into either projection format.
            .filter(|save| save.region() == region)
            .collect::<Vec<_>>();
        let mut identities = HashSet::new();
        if candidates
            .iter()
            .any(|save| !identities.insert(save.identity()))
        {
            return Err(Error::Unsupported(
                "canonical GameCube storage contains duplicate save identities".to_owned(),
            ));
        }
        candidates
            .sort_by_key(|save| (!required_ids.contains(&save.depot_id().0), save.file_name()));

        let mut projected = Vec::new();
        let mut blocks = 0u32;
        let capacity_blocks = u32::from(raw::card::MC251_BLOCKS);
        let target_blocks = capacity_blocks * TARGET_CAPACITY_PERCENT / 100;
        for save in candidates {
            let is_required = required_ids.contains(&save.depot_id().0);
            let save_blocks = u32::from(save.block_count());
            if projected.len() == raw::card::DIRECTORY_ENTRIES
                || blocks + save_blocks > capacity_blocks
            {
                if is_required {
                    return Err(Error::Unsupported(
                        "the required GameCube saves do not fit on an MC-251".to_owned(),
                    ));
                }
                continue;
            }
            if !is_required && blocks + save_blocks > target_blocks {
                continue;
            }
            blocks += save_blocks;
            projected.push(save);
        }
        Ok((region, projected))
    }

    fn write_back(&self, projected: &[Save<'_>]) -> WriteBack<Vec<u8>> {
        WriteBack::new(
            self.storage.clone(),
            projected
                .iter()
                .map(|save| (save.identity(), vec![Self::save_path(save)])),
        )
    }

    fn file_names(saves: &[Save<'_>]) -> Vec<String> {
        let mut names = HashSet::new();
        saves
            .iter()
            .map(|save| {
                let mut name = save.file_name();
                while !names.insert(name.clone()) {
                    name.insert(name.len() - 4, '0');
                }
                name
            })
            .collect()
    }

    fn folder_save(
        known: Option<&Vec<u8>>,
        bytes: Vec<u8>,
    ) -> Vec<(Vec<u8>, Option<Save<'static>>)> {
        let header = GciDirent::ref_from_prefix(&bytes)
            .ok()
            .map(|(dirent, _)| dirent.identity());
        match Save::new(bytes) {
            Ok(save) => vec![(save.identity(), Some(save))],
            Err(_) => header
                .into_iter()
                .chain(known.cloned())
                .map(|identity| (identity, None))
                .collect(),
        }
    }

    fn save_path(save: &Save<'_>) -> String {
        format!("{SAVE_ROOT}/{}", save.file_name())
    }

    fn reconcile(
        write_back: &WriteBack<Vec<u8>>,
        region: Region,
        saves: &[(Vec<u8>, Option<Save<'_>>)],
    ) -> Result<(), Error> {
        let entries = saves
            .iter()
            .map(|(identity, save)| WriteBackEntry {
                identity: identity.clone(),
                paths: save.iter().map(Self::save_path).collect(),
                contents: save
                    .as_ref()
                    .filter(|save| save.region() == region)
                    .map(|save| vec![Cow::Borrowed(save.as_bytes())]),
            })
            .collect::<Vec<_>>();
        write_back.pass(&entries)
    }
}

impl From<gci::ParseError> for Error {
    fn from(error: gci::ParseError) -> Self {
        Self::MalformedMetadata {
            file: "GameCube GCI".to_owned(),
            reason: error.to_string(),
        }
    }
}

impl From<raw::card::ParseError> for Error {
    fn from(error: raw::card::ParseError) -> Self {
        Self::MalformedMetadata {
            file: "GameCube memory card".to_owned(),
            reason: error.to_string(),
        }
    }
}

impl MemoryCardCodec for GameCube {
    type Save = Save<'static>;

    type Fingerprint = Vec<(Vec<u8>, Option<(u64, Timestamp)>)>;

    const PLATFORM: &'static str = "NINTENDO_GCN";

    const RAW_RECONCILE_NAME: &'static str = "gamecube-memory-card";

    const NAME: &'static str = "GameCube";

    const DEBUG_NAME: &'static str = "GameCubeMemoryCard";

    const SETTLE: Duration = Duration::from_millis(100);

    fn saves(card: &GameCubeMemoryCard) -> Vec<Save<'static>> {
        let Ok(entries) = card.storage.read_dir(SAVE_ROOT, false) else {
            return Vec::new();
        };
        let mut saves = entries
            .filter(|entry| {
                entry.metadata.kind == EntryKind::File
                    && entry.name.to_ascii_lowercase().ends_with(".gci")
            })
            .filter_map(|entry| Save::new(card.read_file(&entry.path).ok()?).ok())
            .collect::<Vec<_>>();
        saves.sort_by_key(Save::file_name);
        saves
    }

    fn depot_id(save: &Save<'static>) -> SaveDepotId {
        save.depot_id()
    }

    fn infer_save_depot(package: &Package) -> SaveDepotId {
        let serial = package
            .serial()
            .expect("a GameCube package must expose a product code");
        GameCubeDiscId::new(serial.trim().as_bytes())
            .expect("a GameCube product code contains six ASCII letters or digits")
            .into()
    }

    fn describe_save(
        card: &GameCubeMemoryCard,
        save: &Save<'static>,
    ) -> Result<SaveDescriptor, Error> {
        let (title, description) = save
            .comments()
            .map(|(title, description)| (title.into_owned(), description.into_owned()))
            .unwrap_or_else(|| {
                (
                    String::from_utf8_lossy(save.console_name()).into_owned(),
                    String::from_utf8_lossy(save.game_code()).into_owned(),
                )
            });
        let path = GameCubeMemoryCard::save_path(save);
        let timestamp = card
            .storage
            .metadata(&path)
            .map(|metadata| metadata.mtime)
            .unwrap_or_else(|_| Timestamp::now());
        Ok(SaveDescriptor {
            id: save.depot_id(),
            title,
            description,
            timestamp,
            root_path: path,
        })
    }

    fn read_icon(
        _card: &GameCubeMemoryCard,
        save: &Save<'static>,
    ) -> Result<Option<SaveIcon>, Error> {
        Ok(save.read_icon())
    }

    fn blocks(_card: &GameCubeMemoryCard, saves: &[Save<'static>]) -> Result<Option<u64>, Error> {
        Ok(Some(
            saves.iter().map(|save| u64::from(save.block_count())).sum(),
        ))
    }

    fn blobs(_card: &GameCubeMemoryCard, save: Save<'static>) -> Result<Vec<SaveBlob>, Error> {
        Ok(vec![SaveBlob {
            target_path: PathBuf::from(GameCubeMemoryCard::save_path(&save)),
            blake3: *blake3::hash(save.as_bytes()).as_bytes(),
            bytes: save.as_bytes().to_vec(),
        }])
    }

    fn snapshot(card: &GameCubeMemoryCard, saves: &[SaveDepotId]) -> Self::Fingerprint {
        let selected = saves.iter().map(|id| id.0).collect::<HashSet<_>>();
        Self::saves(card)
            .into_iter()
            .filter(|save| selected.is_empty() || selected.contains(&save.depot_id().0))
            .map(|save| {
                let path = GameCubeMemoryCard::save_path(&save);
                let metadata = card
                    .storage
                    .metadata(&path)
                    .ok()
                    .map(|metadata| (metadata.len, metadata.mtime));
                (save.identity(), metadata)
            })
            .collect()
    }

    fn install_save<'a>(
        card: &'a GameCubeMemoryCard,
        blobs: SaveBlobStream<'a>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>> {
        Box::pin(async move {
            let mut blobs = blobs;
            let mut installed = None;
            let mut representative = None;
            while let Some(blob) = blobs.next().await {
                if *blake3::hash(&blob.bytes).as_bytes() != blob.blake3 {
                    return Err(Error::IntegrityMatchFailed {
                        failed: blob.target_path.to_string_lossy().into_owned(),
                    });
                }
                let save = Save::new(blob.bytes)?;
                if installed.is_some_and(|id| id != save.depot_id()) {
                    return Err(Error::Unsupported(
                        "a GameCube save install may contain only one depot".to_owned(),
                    ));
                }
                let path = GameCubeMemoryCard::save_path(&save);
                card.storage.write_if_changed(&path, save.as_bytes())?;
                installed = Some(save.depot_id());
                representative.get_or_insert(save);
            }
            Self::describe_save(card, &representative.ok_or(Error::InstallIncomplete)?)
        })
    }

    fn reconcile(card: &GameCubeMemoryCard, primary: &[SaveDepotId]) -> Result<Reconcile, Error> {
        let (region, projected) = card.project(primary)?;
        let write_back = card.write_back(&projected);
        let blocks = u32::from(raw::card::MC251_BLOCKS);
        Ok(Arc::new(move |bytes| {
            let Ok(image) = raw::card::MemoryCard::new(bytes, blocks) else {
                return Ok(());
            };
            let Ok(saves) = image.lenient_saves() else {
                return Ok(());
            };
            GameCubeMemoryCard::reconcile(&write_back, region, &saves)
        }))
    }

    fn codec_view(
        card: &GameCubeMemoryCard,
        primary: &[SaveDepotId],
        codec: Arc<dyn FolderCodec>,
    ) -> Result<MemoryCardView, Error> {
        let (region, projected) = card.project(primary)?;
        let write_back = card.write_back(&projected);
        let names = GameCubeMemoryCard::file_names(&projected);
        let identities = names
            .iter()
            .zip(&projected)
            .map(|(name, save)| (name.clone(), save.identity()))
            .collect::<HashMap<_, _>>();
        let input = FolderBuild {
            context: FolderFiles::new(),
            saves: names
                .into_iter()
                .zip(&projected)
                .map(|(name, save)| {
                    FolderSave::GameCube(GameCubeFolderSave {
                        name,
                        gci: save.as_bytes().to_vec(),
                    })
                })
                .collect(),
        };
        let storage = FolderCodecStorage::new(codec, input, move |split| {
            let saves = split
                .entries
                .into_iter()
                .flat_map(|entry| {
                    let bytes = match entry.save {
                        Some(FolderSave::GameCube(save)) => save.gci,
                        _ => Vec::new(),
                    };
                    GameCubeMemoryCard::folder_save(identities.get(&entry.name), bytes)
                })
                .collect::<Vec<_>>();
            GameCubeMemoryCard::reconcile(&write_back, region, &saves)
        })?;
        MemoryCardView::new(
            Arc::new(crate::ReconcileStorage::new(
                storage,
                "polymer-gci-codec-writeback",
            )?),
            "",
        )
    }

    fn raw_image(card: &GameCubeMemoryCard, primary: &[SaveDepotId]) -> Result<Vec<u8>, Error> {
        let (region, projected) = card.project(primary)?;
        let mut image = raw::card::MemoryCard::empty(u32::from(raw::card::MC251_BLOCKS))?;
        image.initialize_header(card.id, region)?;
        let saves = projected
            .iter()
            .map(|save| Save::new(save.as_bytes()))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(image.with_saves(saves)?)
    }
}
