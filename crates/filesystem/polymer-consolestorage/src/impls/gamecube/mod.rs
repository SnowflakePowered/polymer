pub mod gci;
mod raw;

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use zerocopy::FromBytes;

use self::gci::{GciDirent, Region, Save};
use crate::impls::GameCubeDiscId;
use crate::impls::memorycard::{
    CanonicalMemoryCard, CardBudget, FolderCodecStorage, MemoryCardCodec, RawMemoryCardImage,
    SAVE_ROOT, WriteBack, WriteBackEntry,
};
use crate::savegame::{
    Package, SaveBlob, SaveBlobStream, SaveDepotId, SaveDescriptor, icons::IconSave,
    icons::SaveIcon,
};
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
        let (required_ids, grouped_ids) = CardBudget::tiers(primary, None);
        let mut candidates = GameCube::saves(self)
            .into_iter()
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
        candidates.sort_by_key(|save| {
            (
                CardBudget::classify(save.depot_id().0, &required_ids, &grouped_ids),
                save.file_name(),
            )
        });
        let projected = CardBudget::new(
            usize::from(raw::card::MC251_BLOCKS),
            Some(raw::card::DIRECTORY_ENTRIES),
        )
        .pack(
            candidates,
            |save| CardBudget::classify(save.depot_id().0, &required_ids, &grouped_ids),
            |save, _| Ok(usize::from(save.block_count())),
            |_| "the required GameCube saves do not fit on an MC-251".to_owned(),
        )?;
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
    const DEFAULT_DEVICE: &'static str = "slotA";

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
        Ok(SaveDescriptor {
            id: save.depot_id(),
            title,
            description,
            timestamp: card.modified(&path).unwrap_or_else(Timestamp::now),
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
        card.snapshot_paths(saves, GameCubeMemoryCard::save_path, Save::identity)
    }

    fn install_save<'a>(
        card: &'a GameCubeMemoryCard,
        _: crate::history::SaveTransaction<'a>,
        blobs: SaveBlobStream<'a>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>> {
        card.install_single_file(blobs, |_target, bytes| {
            let save = Save::new(bytes.to_vec())?;
            let path = GameCubeMemoryCard::save_path(&save);
            Ok((save, path))
        })
    }

    fn reconcile(card: &GameCubeMemoryCard, primary: &[SaveDepotId]) -> Result<Reconcile, Error> {
        let (region, projected) = card.project(primary)?;
        let write_back = card.write_back(&projected);
        let blocks = u32::from(raw::card::MC251_BLOCKS);
        Ok(Arc::new(move |bytes| {
            GameCubeMemoryCard::reconcile_raw::<_, raw::card::MemoryCard<'_>>(
                &write_back,
                bytes,
                blocks,
                |identity, save| WriteBackEntry {
                    identity,
                    paths: save.iter().map(GameCubeMemoryCard::save_path).collect(),
                    contents: save
                        .filter(|save| save.region() == region)
                        .map(|save| vec![Cow::Owned(save.as_bytes().to_vec())]),
                },
            )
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
