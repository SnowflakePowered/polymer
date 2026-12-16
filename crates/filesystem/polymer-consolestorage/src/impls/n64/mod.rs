mod raw;

use std::collections::HashSet;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use jiff::Timestamp;

use self::raw::{ControllerPak, DATA_PAGES, NATIVE_ID_SIZE, NOTES, Save};
use crate::impls::{
    Nintendo64GameCode,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NoteHandle {
    native_id: [u8; NATIVE_ID_SIZE],
}

impl NoteHandle {
    fn from_native_name(name: &str) -> Option<Self> {
        if name.len() != NATIVE_ID_SIZE * 2 {
            return None;
        }
        let mut native_id = [0; NATIVE_ID_SIZE];
        for (byte, digits) in native_id.iter_mut().zip(name.as_bytes().chunks_exact(2)) {
            *byte = u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?;
        }
        Some(Self { native_id })
    }

    fn from_data_path(path: &str) -> Option<Self> {
        let (root, name) = path.split_once('/')?;
        (root == SAVE_ROOT).then_some(())?;
        Self::from_native_name(name)
    }

    fn data_path(&self) -> String {
        let name = self
            .native_id
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        format!("{SAVE_ROOT}/{name}")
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
    fn read_payload(&self, note: &NoteHandle) -> Result<Vec<u8>, Error> {
        self.read_file(&note.data_path())
    }

    fn project(&self, primary: &[SaveDepotId]) -> Result<(Vec<u8>, Vec<NoteHandle>), Error> {
        let target_pages = DATA_PAGES * TARGET_CAPACITY_PERCENT as usize / 100;
        let primary = primary.iter().map(|id| id.0).collect::<HashSet<_>>();
        let mut notes = Nintendo64::saves(self);
        notes.sort_by_key(|note| !primary.contains(&note.depot_id().0));
        let mut pak = ControllerPak::empty(DATA_PAGES as u32)?;
        let mut projected = Vec::new();
        let mut used = 0;
        for note in notes {
            let payload = self.read_payload(&note)?;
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

impl MemoryCardCodec for Nintendo64 {
    type Save = NoteHandle;

    type Fingerprint = Vec<(u64, Option<(u64, Timestamp)>)>;

    const PLATFORM: &'static str = "NINTENDO_N64";

    const RAW_RECONCILE_NAME: &'static str = "n64-controller-pak";

    const NAME: &'static str = "Nintendo 64";

    const DEBUG_NAME: &'static str = "ControllerPakCard";

    const SETTLE: Duration = Duration::from_millis(50);

    fn saves(card: &ControllerPakCard) -> Vec<NoteHandle> {
        let Ok(entries) = card.storage.read_dir(SAVE_ROOT, false) else {
            return Vec::new();
        };
        let mut notes = entries
            .filter(|entry| entry.metadata.kind == EntryKind::File)
            .filter_map(|entry| NoteHandle::from_native_name(&entry.name))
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
        let payload = card.read_payload(note)?;
        let save = Save::from_canonical(&payload)?;
        let timestamp = card
            .storage
            .metadata(&note.data_path())
            .map(|metadata| metadata.mtime)
            .unwrap_or_else(|_| Timestamp::now());
        Ok(SaveDescriptor {
            id: note.depot_id(),
            title: save.note().title(),
            description: String::from_utf8_lossy(&save.note().game_code).into_owned(),
            timestamp,
            root_path: note.data_path(),
        })
    }

    fn read_icon(_card: &ControllerPakCard, _note: &NoteHandle) -> Result<Option<SaveIcon>, Error> {
        Ok(None)
    }

    fn blocks(card: &ControllerPakCard, notes: &[NoteHandle]) -> Result<Option<u64>, Error> {
        let mut pages = 0;
        for note in notes {
            pages += Save::from_canonical(&card.read_payload(note)?)?.pages() as u64;
        }
        Ok(Some(pages))
    }

    fn blobs(card: &ControllerPakCard, note: NoteHandle) -> Result<Vec<SaveBlob>, Error> {
        let bytes = card.read_payload(&note)?;
        Ok(vec![SaveBlob {
            target_path: PathBuf::from(note.data_path()),
            blake3: *blake3::hash(&bytes).as_bytes(),
            bytes,
        }])
    }

    fn snapshot(card: &ControllerPakCard, saves: &[SaveDepotId]) -> Self::Fingerprint {
        let ids = saves.iter().map(|id| id.0).collect::<HashSet<_>>();
        Self::saves(card)
            .into_iter()
            .filter(|note| ids.is_empty() || ids.contains(&note.depot_id().0))
            .map(|note| {
                let metadata = card
                    .storage
                    .metadata(&note.data_path())
                    .ok()
                    .map(|metadata| (metadata.len, metadata.mtime));
                (note.depot_id().0, metadata)
            })
            .collect()
    }

    fn install_save<'a>(
        card: &'a ControllerPakCard,
        blobs: SaveBlobStream<'a>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>> {
        Box::pin(async move {
            let mut blobs = blobs;
            let mut representative = None::<NoteHandle>;
            while let Some(blob) = blobs.next().await {
                let target = blob.target_path.to_string_lossy().replace('\\', "/");
                let note = NoteHandle::from_data_path(&target)
                    .ok_or_else(|| Error::InvalidPath(target.clone()))?;
                if representative
                    .as_ref()
                    .is_some_and(|first| first.depot_id() != note.depot_id())
                {
                    return Err(Error::Unsupported(
                        "a Controller Pak save install may contain only one depot".to_owned(),
                    ));
                }
                Save::from_canonical(&blob.bytes)?;
                let written = card
                    .storage
                    .install_file(Box::new(Cursor::new(blob.bytes)), &note.data_path())
                    .await?;
                if written.blake3 != blob.blake3 {
                    return Err(Error::IntegrityMatchFailed { failed: target });
                }
                representative.get_or_insert(note);
            }
            let note = representative.ok_or(Error::InstallIncomplete)?;
            Self::describe_save(card, &note)
        })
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

    fn view(
        card: &ControllerPakCard,
        primary: &[SaveDepotId],
        format: &str,
    ) -> Result<MemoryCardView, Error> {
        if format != "raw" {
            return Err(Error::Unsupported(format!(
                "Controller Paks do not support the '{format}' format"
            )));
        }
        card.raw_view(primary)
    }

    fn raw_image(card: &ControllerPakCard, primary: &[SaveDepotId]) -> Result<Vec<u8>, Error> {
        Ok(card.project(primary)?.0)
    }
}
