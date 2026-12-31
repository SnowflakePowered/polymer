mod raw;

use std::sync::Arc;

use jiff::Timestamp;

use self::raw::{ControllerPak, DATA_PAGES, NATIVE_ID_SIZE, NOTES, Save};
use crate::impls::{
    Nintendo64GameCode,
    memorycard::{
        CanonicalMemoryCard, CardBudget, HexName, MemoryCardCodec, RawMemoryCardImage, SAVE_ROOT,
        SaveFile, WriteBack, WriteBackEntry,
    },
};
use crate::savegame::{Package, SaveBlob, SaveBlobStream, SaveDepotId, SaveDescriptor};
use crate::{BoxFuture, EntryKind, Error, Reconcile, Storage};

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
    fn save_blocks(bytes: &[u8]) -> Result<u64, Error> {
        Ok(Save::from_canonical(bytes)?.pages() as u64)
    }

    fn project(&self, primary: &[SaveDepotId]) -> Result<(Vec<u8>, Vec<NoteHandle>), Error> {
        let (primary_ids, grouped_ids) = CardBudget::tiers(primary, None);
        let mut notes = Nintendo64::saves(self);
        notes.sort_by_key(|note| {
            CardBudget::classify(note.depot_id().0, &primary_ids, &grouped_ids)
        });
        let loaded = notes
            .into_iter()
            .map(|note| Ok((note.clone(), self.read_file(&note.data_path())?)))
            .collect::<Result<Vec<_>, Error>>()?;
        let packed = CardBudget::new(DATA_PAGES, Some(NOTES)).pack(
            loaded,
            |(note, _)| CardBudget::classify(note.depot_id().0, &primary_ids, &grouped_ids),
            |(_, payload), _| Ok(Save::from_canonical(payload)?.pages()),
            |_| format!("primary saves require more than {DATA_PAGES} Controller Pak pages"),
        )?;
        let mut pak = ControllerPak::empty(DATA_PAGES as u32)?;
        let mut projected = Vec::with_capacity(packed.len());
        for (note, payload) in packed {
            pak.append_save(Save::from_canonical(&payload)?)?;
            projected.push(note);
        }
        Ok((pak.into_owned(), projected))
    }

    fn reconcile(write_back: &WriteBack<[u8; NATIVE_ID_SIZE]>, image: &[u8]) -> Result<(), Error> {
        Self::reconcile_raw::<_, ControllerPak<'_>>(
            write_back,
            image,
            DATA_PAGES as u32,
            |native_id, save| WriteBackEntry {
                identity: native_id,
                paths: vec![NoteHandle { native_id }.data_path()],
                contents: save.map(|save| vec![save.canonical().into()]),
            },
        )
    }
}

impl MemoryCardCodec for Nintendo64 {
    type Save = NoteHandle;

    type Fingerprint = Vec<(String, Option<(u64, Timestamp)>)>;

    const PLATFORM: &'static str = "NINTENDO_N64";
    const DEFAULT_DEVICE: &'static str = "pak1";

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

    fn depot_id(note: &NoteHandle) -> SaveDepotId {
        note.depot_id()
    }

    fn infer_save_depot(package: &Package) -> SaveDepotId {
        package
            .serial()
            .and_then(Nintendo64GameCode::from_serial)
            .map_or(SaveDepotId(0), SaveDepotId::from)
    }

    fn describe_save(card: &ControllerPakCard, note: &NoteHandle) -> Result<SaveDescriptor, Error> {
        let path = note.data_path();
        let payload = card.read_file(&path)?;
        let save = Save::from_canonical(&payload)?;
        Ok(SaveDescriptor {
            id: note.depot_id(),
            title: save.note().title(),
            description: String::from_utf8_lossy(&save.note().game_code).into_owned(),
            timestamp: card.modified(&path).unwrap_or_else(Timestamp::now),
            root_path: path,
        })
    }

    fn blocks(card: &ControllerPakCard, notes: &[NoteHandle]) -> Result<Option<u64>, Error> {
        let mut total = 0;
        for note in notes {
            total += ControllerPakCard::save_blocks(&card.read_file(&note.data_path())?)?;
        }
        Ok(Some(total))
    }

    fn blobs(card: &ControllerPakCard, note: NoteHandle) -> Result<Vec<SaveBlob>, Error> {
        card.single_file_blobs(note.data_path())
    }

    fn snapshot(card: &ControllerPakCard, saves: &[SaveDepotId]) -> Self::Fingerprint {
        card.snapshot_paths(saves, NoteHandle::data_path, NoteHandle::data_path)
    }

    fn install_save<'a>(
        card: &'a ControllerPakCard,
        _: crate::history::SaveTransaction<'a>,
        blobs: SaveBlobStream<'a>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>> {
        card.install_save_file(blobs, ControllerPakCard::save_blocks)
    }

    fn reconcile(card: &ControllerPakCard, primary: &[SaveDepotId]) -> Result<Reconcile, Error> {
        let (_, projected) = card.project(primary)?;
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

    fn raw_image(card: &ControllerPakCard, primary: &[SaveDepotId]) -> Result<Vec<u8>, Error> {
        Ok(card.project(primary)?.0)
    }
}
