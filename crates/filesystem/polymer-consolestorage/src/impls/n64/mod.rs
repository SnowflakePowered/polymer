mod raw;

use std::collections::HashSet;
use std::sync::Arc;

use jiff::Timestamp;

use self::raw::{ControllerPak, DATA_PAGES, NATIVE_ID_SIZE, NOTES, Save};
use crate::impls::{
    Nintendo64GameCode,
    memorycard::{
        CanonicalMemoryCard, HexName, RawMemoryCardImage, SAVE_ROOT, SaveFile, SaveFileCodec,
        WriteBack, WriteBackEntry,
    },
};
use crate::savegame::{Package, SaveDepotId, SaveDescriptor};
use crate::savegroups::TARGET_CAPACITY_PERCENT;
use crate::{EntryKind, Error, Reconcile, Storage};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NoteHandle {
    native_id: [u8; NATIVE_ID_SIZE],
}

impl SaveFile for NoteHandle {
    fn from_data_path(path: &str) -> Option<Self> {
        let (root, name) = path.split_once('/')?;
        (root == SAVE_ROOT).then_some(())?;
        HexName::parse(name).map(|HexName(native_id)| Self { native_id })
    }

    fn data_path(&self) -> String {
        format!("{SAVE_ROOT}/{}", HexName(self.native_id))
    }

    fn depot_id(&self) -> SaveDepotId {
        Nintendo64GameCode::new(&self.native_id[..4]).map_or(SaveDepotId(0), SaveDepotId::from)
    }
}

impl From<raw::ParseError> for Error {
    fn from(error: raw::ParseError) -> Self {
        Self::MalformedMetadata {
            file: "Nintendo 64 Controller Pak".to_owned(),
            reason: error.to_string(),
        }
    }
}

pub struct Nintendo64;

pub type ControllerPakCard = CanonicalMemoryCard<Nintendo64>;

impl ControllerPakCard {
    fn reconcile(write_back: &WriteBack<[u8; NATIVE_ID_SIZE]>, image: &[u8]) -> Result<(), Error> {
        let Ok(pak) = ControllerPak::new(image, DATA_PAGES as u32) else {
            return Ok(());
        };
        let Ok(saves) = pak.lenient_saves() else {
            return Ok(());
        };
        let entries = saves
            .into_iter()
            .map(|(native_id, save)| WriteBackEntry {
                identity: native_id,
                paths: vec![NoteHandle { native_id }.data_path()],
                contents: save.map(|save| vec![save.canonical().into()]),
            })
            .collect::<Vec<_>>();
        write_back.pass(&entries)
    }
}

impl SaveFileCodec for Nintendo64 {
    type Save = NoteHandle;

    const PLATFORM: &'static str = "NINTENDO_N64";

    const RAW_RECONCILE_NAME: &'static str = "n64-controller-pak";

    const NAME: &'static str = "Nintendo 64";

    const DEBUG_NAME: &'static str = "ControllerPakCard";

    fn saves(card: &ControllerPakCard) -> Vec<NoteHandle> {
        let Ok(entries) = card.storage.read_dir(SAVE_ROOT, false) else {
            return Vec::new();
        };
        let mut notes = entries
            .filter(|entry| entry.metadata.kind == EntryKind::File)
            .filter_map(|entry| HexName::parse(&entry.name))
            .map(|HexName(native_id)| NoteHandle { native_id })
            .collect::<Vec<_>>();
        notes.sort_by_key(|note| note.native_id);
        notes
    }

    fn infer_save_depot(package: &Package) -> SaveDepotId {
        package
            .serial()
            .and_then(Nintendo64GameCode::from_serial)
            .map_or(SaveDepotId(0), SaveDepotId::from)
    }

    fn describe_save(card: &ControllerPakCard, note: &NoteHandle) -> Result<SaveDescriptor, Error> {
        let payload = card.read_save(note)?;
        let save = Save::from_canonical(&payload)?;
        Ok(SaveDescriptor {
            id: note.depot_id(),
            title: save.note().title(),
            description: String::from_utf8_lossy(&save.note().game_code).into_owned(),
            timestamp: card.modified(note).unwrap_or_else(Timestamp::now),
            root_path: note.data_path(),
        })
    }

    fn save_blocks(bytes: &[u8]) -> Result<u64, Error> {
        Ok(Save::from_canonical(bytes)?.pages() as u64)
    }

    fn project(
        card: &ControllerPakCard,
        primary: &[SaveDepotId],
    ) -> Result<(Vec<u8>, Vec<NoteHandle>), Error> {
        let target_pages = DATA_PAGES * TARGET_CAPACITY_PERCENT as usize / 100;
        let primary = primary.iter().map(|id| id.0).collect::<HashSet<_>>();
        let mut notes = Self::saves(card);
        notes.sort_by_key(|note| !primary.contains(&note.depot_id().0));
        let mut pak = ControllerPak::empty(DATA_PAGES as u32)?;
        let mut projected = Vec::new();
        let mut used = 0;
        for note in notes {
            let payload = card.read_save(&note)?;
            let save = Save::from_canonical(&payload)?;
            let preferred = primary.contains(&note.depot_id().0);
            let limit = if preferred { DATA_PAGES } else { target_pages };
            if projected.len() == NOTES || used + save.pages() > limit {
                if preferred {
                    return Err(Error::Unsupported(format!(
                        "primary saves require more than {DATA_PAGES} Controller Pak pages"
                    )));
                }
                continue;
            }
            used += save.pages();
            pak.append_save(save)?;
            projected.push(note);
        }
        Ok((pak.into_owned(), projected))
    }

    fn reconcile(card: &ControllerPakCard, primary: &[SaveDepotId]) -> Result<Reconcile, Error> {
        let (_, projected) = Self::project(card, primary)?;
        let write_back = WriteBack::new(
            card.storage.clone(),
            projected
                .iter()
                .map(|note| (note.native_id, vec![note.data_path()])),
        );
        Ok(Arc::new(move |bytes| {
            ControllerPakCard::reconcile(&write_back, bytes)
        }))
    }
}
