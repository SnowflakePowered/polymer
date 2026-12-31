mod raw;

use std::borrow::Cow;
use std::sync::Arc;

use jiff::Timestamp;

pub(crate) use self::raw::Save as IconSaveContainer;
use self::raw::{BLOCK_SIZE, NATIVE_ID_SIZE};
use crate::impls::{
    SonyProductCode,
    memorycard::{
        CanonicalMemoryCard, CardBudget, MemoryCardCodec, RawMemoryCardImage, SAVE_ROOT, SaveFile,
        WriteBack, WriteBackEntry,
    },
};
use crate::savegame::{
    Package, SaveBlob, SaveBlobStream, SaveDepotId, SaveDescriptor, icons::IconSave,
    icons::SaveIcon,
};
use crate::savegroups::PS1_SAVE_GROUPS;
use crate::{BoxFuture, EntryKind, Error, Reconcile, Storage, VolumeStorage};

const SAVE_HEADER_SIZE: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SaveDataHandle {
    native_id: [u8; NATIVE_ID_SIZE],
}

impl SaveDataHandle {
    fn from_native_id(native_id: [u8; NATIVE_ID_SIZE]) -> Self {
        Self { native_id }
    }

    fn from_native_name(name: &str) -> Option<Self> {
        let bytes = name.as_bytes();
        if bytes.is_empty()
            || bytes.len() > NATIVE_ID_SIZE
            || name.starts_with('.')
            || name.contains(['/', '\\'])
        {
            return None;
        }
        let mut native_id = [0; NATIVE_ID_SIZE];
        native_id[..bytes.len()].copy_from_slice(bytes);
        Some(Self::from_native_id(native_id))
    }

    fn native_name(&self) -> String {
        String::from_utf8_lossy(&self.native_id)
            .trim_end_matches('\0')
            .to_owned()
    }
}

impl SaveFile for SaveDataHandle {
    fn from_data_path(path: &str) -> Option<Self> {
        let mut components = path.split('/');
        if components.next()? != SAVE_ROOT {
            return None;
        }
        let save = Self::from_native_name(components.next()?)?;
        components.next().is_none().then_some(save)
    }

    fn data_path(&self) -> String {
        format!("{SAVE_ROOT}/{}", self.native_name())
    }

    fn depot_id(&self) -> SaveDepotId {
        SonyProductCode::new(&self.native_id[..SAVE_HEADER_SIZE])
            .expect("a PlayStation save has a product-code native ID")
            .into()
    }
}

impl From<raw::ParseError> for Error {
    fn from(error: raw::ParseError) -> Self {
        Self::MalformedMetadata {
            file: "PlayStation memory card".to_owned(),
            reason: error.to_string(),
        }
    }
}

pub struct Playstation;

pub type PlaystationMemoryCard = CanonicalMemoryCard<Playstation>;

impl PlaystationMemoryCard {
    pub async fn metadata(&self) -> Result<crate::VolumeInfo, Error> {
        self.storage.require_volumeinfo().await
    }

    fn save_blocks(bytes: &[u8]) -> Result<u64, Error> {
        Ok(bytes.len().max(1).div_ceil(BLOCK_SIZE) as u64)
    }

    fn project(&self, primary: &[SaveDepotId]) -> Result<(Vec<u8>, Vec<SaveDataHandle>), Error> {
        let capacity_blocks = <raw::MemoryCard<'_> as RawMemoryCardImage>::MAX_BLOCKS;
        let (primary_ids, grouped_ids) = CardBudget::tiers(primary, Some(&PS1_SAVE_GROUPS));
        let mut saves = Playstation::saves(self);
        saves.sort_by_key(|save| {
            CardBudget::classify(save.depot_id().0, &primary_ids, &grouped_ids)
        });
        let loaded = saves
            .into_iter()
            .map(|save| Ok((save.clone(), self.read_file(&save.data_path())?)))
            .collect::<Result<Vec<_>, Error>>()?;
        let packed = CardBudget::new(capacity_blocks as usize, None).pack(
            loaded,
            |(save, _)| CardBudget::classify(save.depot_id().0, &primary_ids, &grouped_ids),
            |(_, payload), _| Ok(payload.len().max(1).div_ceil(BLOCK_SIZE)),
            |_| format!("primary saves require more than {capacity_blocks} PlayStation blocks"),
        )?;
        let mut image = raw::MemoryCard::empty(capacity_blocks)?;
        let mut projected = Vec::with_capacity(packed.len());
        for (save, payload) in packed {
            image.append_save(raw::Save::new(&save.native_id, &payload)?)?;
            projected.push(save);
        }
        Ok((image.into_owned(), projected))
    }

    fn reconcile(write_back: &WriteBack<[u8; NATIVE_ID_SIZE]>, image: &[u8]) -> Result<(), Error> {
        let blocks = <raw::MemoryCard<'_> as RawMemoryCardImage>::MAX_BLOCKS;
        Self::reconcile_raw::<_, raw::MemoryCard<'_>>(
            write_back,
            image,
            blocks,
            |native_id, raw_save| WriteBackEntry {
                identity: native_id,
                paths: vec![SaveDataHandle::from_native_id(native_id).data_path()],
                contents: raw_save.map(|raw_save| {
                    let mut bytes = Vec::with_capacity(raw_save.block_count() * BLOCK_SIZE);
                    raw_save
                        .blocks()
                        .for_each(|block| bytes.extend_from_slice(block));
                    vec![Cow::Owned(bytes)]
                }),
            },
        )
    }
}

impl MemoryCardCodec for Playstation {
    type Save = SaveDataHandle;

    type Fingerprint = Vec<(String, Option<(u64, Timestamp)>)>;

    const PLATFORM: &'static str = "SONY_PSX";
    const DEFAULT_DEVICE: &'static str = "card1";

    const RAW_RECONCILE_NAME: &'static str = "ps1-memory-card";

    const NAME: &'static str = "PlayStation";

    const DEBUG_NAME: &'static str = "PlaystationMemoryCard";

    fn saves(card: &PlaystationMemoryCard) -> Vec<SaveDataHandle> {
        let Ok(entries) = card.storage.read_dir(SAVE_ROOT, false) else {
            return Vec::new();
        };
        let mut saves = entries
            .filter(|entry| entry.metadata.kind == EntryKind::File)
            .filter_map(|entry| SaveDataHandle::from_native_name(&entry.name))
            .collect::<Vec<_>>();
        saves.sort_by_key(|left| left.native_id);
        saves
    }

    fn depot_id(save: &SaveDataHandle) -> SaveDepotId {
        save.depot_id()
    }

    fn infer_save_depot(package: &Package) -> SaveDepotId {
        let serial = package
            .serial()
            .expect("a PlayStation package must expose a product serial");
        SonyProductCode::depot_id_from_serial(serial)
    }

    fn describe_save(
        card: &PlaystationMemoryCard,
        save: &SaveDataHandle,
    ) -> Result<SaveDescriptor, Error> {
        let path = save.data_path();
        let payload = card.read_file(&path)?;
        let parsed = raw::Save::new(&save.native_id, &payload)?;
        let header = parsed.describe()?;
        let title = header.title.into_owned();
        let title = if title.is_empty() {
            save.native_name()
        } else {
            title
        };
        Ok(SaveDescriptor {
            id: save.depot_id(),
            title,
            description: save.native_name(),
            timestamp: card.modified(&path).unwrap_or_else(Timestamp::now),
            root_path: path,
        })
    }

    fn read_icon(
        card: &PlaystationMemoryCard,
        save: &SaveDataHandle,
    ) -> Result<Option<SaveIcon>, Error> {
        let payload = card.read_file(&save.data_path())?;
        Ok(raw::Save::new(&save.native_id, &payload)?.read_icon())
    }

    fn blocks(
        card: &PlaystationMemoryCard,
        saves: &[SaveDataHandle],
    ) -> Result<Option<u64>, Error> {
        let mut total = 0;
        for save in saves {
            total += PlaystationMemoryCard::save_blocks(&card.read_file(&save.data_path())?)?;
        }
        Ok(Some(total))
    }

    fn blobs(card: &PlaystationMemoryCard, save: SaveDataHandle) -> Result<Vec<SaveBlob>, Error> {
        card.single_file_blobs(save.data_path())
    }

    fn snapshot(card: &PlaystationMemoryCard, saves: &[SaveDepotId]) -> Self::Fingerprint {
        card.snapshot_paths(saves, SaveDataHandle::data_path, SaveDataHandle::data_path)
    }

    fn install_save<'a>(
        card: &'a PlaystationMemoryCard,
        _: crate::history::SaveTransaction<'a>,
        blobs: SaveBlobStream<'a>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>> {
        card.install_save_file(blobs, PlaystationMemoryCard::save_blocks)
    }

    fn reconcile(
        card: &PlaystationMemoryCard,
        primary: &[SaveDepotId],
    ) -> Result<Reconcile, Error> {
        let (_, projected) = card.project(primary)?;
        let write_back = WriteBack::new(
            card.storage.clone(),
            projected
                .iter()
                .map(|save| (save.native_id, vec![save.data_path()])),
        );
        Ok(Arc::new(move |bytes| {
            PlaystationMemoryCard::reconcile(&write_back, bytes)
        }))
    }

    fn raw_image(card: &PlaystationMemoryCard, primary: &[SaveDepotId]) -> Result<Vec<u8>, Error> {
        Ok(card.project(primary)?.0)
    }
}
