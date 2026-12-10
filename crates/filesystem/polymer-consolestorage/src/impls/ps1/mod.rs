mod raw;

use std::borrow::Cow;
use std::collections::HashSet;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use jiff::Timestamp;

pub(crate) use self::raw::Save as IconSaveContainer;
use self::raw::{BLOCK_SIZE, NATIVE_ID_SIZE};
use crate::impls::{
    SonyProductCode,
    memorycard::{
        CanonicalMemoryCard, MemoryCardCodec, RawMemoryCardImage, SAVE_ROOT, WriteBack,
        WriteBackEntry,
    },
};
use crate::savegame::{
    Package, SaveBlob, SaveBlobStream, SaveDepotId, SaveDescriptor, icons::IconSave,
    icons::SaveIcon,
};
use crate::savegroups::{PS1_SAVE_GROUPS, TARGET_CAPACITY_PERCENT};
use crate::{
    BoxFuture, EntryKind, Error, MemoryCard, MemoryCardView, Reconcile, Storage, VolumeStorage,
};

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

    fn from_data_path(path: &str) -> Option<Self> {
        let mut components = path.split('/');
        if components.next()? != SAVE_ROOT {
            return None;
        }
        let save = Self::from_native_name(components.next()?)?;
        components.next().is_none().then_some(save)
    }

    fn native_name(&self) -> String {
        String::from_utf8_lossy(&self.native_id)
            .trim_end_matches('\0')
            .to_owned()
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
        self.storage.volumeinfo().await?.ok_or(Error::UnclaimedNand)
    }

    fn read_payload(&self, save: &SaveDataHandle) -> Result<Vec<u8>, Error> {
        self.read_file(&save.data_path())
    }

    fn projection_order(
        &self,
        primary: &HashSet<u64>,
        grouped: &HashSet<u64>,
    ) -> Vec<SaveDataHandle> {
        let mut saves = Playstation::saves(self);
        saves.sort_by_key(|save| {
            let id = save.depot_id().0;
            if primary.contains(&id) {
                0
            } else if grouped.contains(&id) {
                1
            } else {
                2
            }
        });
        saves
    }

    fn project(&self, primary: &[SaveDepotId]) -> Result<(Vec<u8>, Vec<SaveDataHandle>), Error> {
        let capacity_blocks = <raw::MemoryCard<'_> as RawMemoryCardImage>::MAX_BLOCKS;
        let target_blocks = capacity_blocks * TARGET_CAPACITY_PERCENT / 100;
        let primary_ids: HashSet<u64> = primary.iter().map(|id| id.0).collect();
        let grouped_ids = PS1_SAVE_GROUPS.members(primary);
        let mut card = raw::MemoryCard::empty(capacity_blocks)?;
        let mut projected = Vec::new();
        for save in self.projection_order(&primary_ids, &grouped_ids) {
            let payload = self.read_payload(&save)?;
            let blocks = payload.len().max(1).div_ceil(BLOCK_SIZE);
            let id = save.depot_id().0;
            let preferred = primary_ids.contains(&id) || grouped_ids.contains(&id);
            if card.next_block() + blocks > capacity_blocks as usize {
                if primary_ids.contains(&save.depot_id().0) {
                    return Err(Error::Unsupported(format!(
                        "primary saves require more than {capacity_blocks} PlayStation blocks"
                    )));
                }
                continue;
            }
            if !preferred && card.next_block() + blocks > target_blocks as usize {
                continue;
            }
            let raw_save = raw::Save::new(&save.native_id, &payload)?;
            card.append_save(raw_save)?;
            projected.push(save);
        }
        Ok((card.into_owned(), projected))
    }

    fn reconcile(write_back: &WriteBack<[u8; NATIVE_ID_SIZE]>, image: &[u8]) -> Result<(), Error> {
        let blocks = <raw::MemoryCard<'_> as RawMemoryCardImage>::MAX_BLOCKS;
        let Ok(card) = raw::MemoryCard::new(image, blocks) else {
            return Ok(());
        };
        let Ok(saves) = card.lenient_saves() else {
            return Ok(());
        };
        let entries = saves
            .into_iter()
            .map(|(native_id, raw_save)| WriteBackEntry {
                identity: native_id,
                paths: vec![SaveDataHandle::from_native_id(native_id).data_path()],
                contents: raw_save.map(|raw_save| {
                    let mut bytes = Vec::with_capacity(raw_save.block_count() * BLOCK_SIZE);
                    raw_save
                        .blocks()
                        .for_each(|block| bytes.extend_from_slice(block));
                    vec![Cow::Owned(bytes)]
                }),
            })
            .collect::<Vec<_>>();
        write_back.pass(&entries)
    }
}

impl MemoryCardCodec for Playstation {
    type Save = SaveDataHandle;

    type Fingerprint = Vec<(u64, Option<(u64, Timestamp)>)>;

    const PLATFORM: &'static str = "SONY_PSX";

    const RAW_RECONCILE_NAME: &'static str = "ps1-memory-card";

    const NAME: &'static str = "PlayStation";

    const DEBUG_NAME: &'static str = "PlaystationMemoryCard";

    const SETTLE: Duration = Duration::from_millis(50);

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
        let payload = card.read_payload(save)?;
        let parsed = raw::Save::new(&save.native_id, &payload)?;
        let header = parsed.describe()?;
        let title = header.title.into_owned();
        let title = if title.is_empty() {
            save.native_name()
        } else {
            title
        };
        let timestamp = card
            .storage
            .metadata(&save.data_path())
            .map(|metadata| metadata.mtime)
            .unwrap_or_else(|_| Timestamp::now());
        Ok(SaveDescriptor {
            id: save.depot_id(),
            title,
            description: save.native_name(),
            timestamp,
            root_path: save.data_path(),
        })
    }

    fn read_icon(
        card: &PlaystationMemoryCard,
        save: &SaveDataHandle,
    ) -> Result<Option<SaveIcon>, Error> {
        let payload = card.read_payload(save)?;
        Ok(raw::Save::new(&save.native_id, &payload)?.read_icon())
    }

    fn blocks(
        card: &PlaystationMemoryCard,
        saves: &[SaveDataHandle],
    ) -> Result<Option<u64>, Error> {
        let mut blocks = 0;
        for save in saves {
            blocks += card.read_payload(save)?.len().max(1).div_ceil(BLOCK_SIZE) as u64;
        }
        Ok(Some(blocks))
    }

    fn blobs(card: &PlaystationMemoryCard, save: SaveDataHandle) -> Result<Vec<SaveBlob>, Error> {
        let bytes = card.read_payload(&save)?;
        Ok(vec![SaveBlob {
            target_path: PathBuf::from(save.data_path()),
            blake3: *blake3::hash(&bytes).as_bytes(),
            bytes,
        }])
    }

    fn snapshot(card: &PlaystationMemoryCard, saves: &[SaveDepotId]) -> Self::Fingerprint {
        let selected = if saves.is_empty() {
            Self::saves(card)
        } else {
            let ids = saves.iter().map(|id| id.0).collect::<HashSet<_>>();
            Self::saves(card)
                .into_iter()
                .filter(|save| ids.contains(&save.depot_id().0))
                .collect()
        };
        selected
            .into_iter()
            .map(|save| {
                let metadata = card
                    .storage
                    .metadata(&save.data_path())
                    .ok()
                    .map(|metadata| (metadata.len, metadata.mtime));
                (save.depot_id().0, metadata)
            })
            .collect()
    }

    fn install_save<'a>(
        card: &'a PlaystationMemoryCard,
        blobs: SaveBlobStream<'a>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>> {
        Box::pin(async move {
            let mut blobs = blobs;
            let mut installed = None::<SaveDepotId>;
            let mut representative = None;
            while let Some(blob) = blobs.next().await {
                let target = blob.target_path.to_string_lossy().replace('\\', "/");
                let save = SaveDataHandle::from_data_path(&target)
                    .ok_or_else(|| Error::InvalidPath(target.clone()))?;
                if installed.is_some_and(|installed| installed != save.depot_id()) {
                    return Err(Error::Unsupported(
                        "a PlayStation save install may contain only one depot".to_owned(),
                    ));
                }
                let written = card
                    .storage
                    .install_file(Box::new(Cursor::new(blob.bytes)), &save.data_path())
                    .await?;
                if written.blake3 != blob.blake3 {
                    return Err(Error::IntegrityMatchFailed { failed: target });
                }
                installed = Some(save.depot_id());
                representative.get_or_insert(save);
            }
            let save = representative.ok_or(Error::InstallIncomplete)?;
            Self::describe_save(card, &save)
        })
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

    fn view(
        card: &PlaystationMemoryCard,
        primary: &[SaveDepotId],
        format: &str,
    ) -> Result<MemoryCardView, Error> {
        if format != "raw" {
            return Err(Error::Unsupported(format!(
                "PlayStation memory cards do not support the '{format}' format"
            )));
        }
        card.raw_view(primary)
    }

    fn raw_image(card: &PlaystationMemoryCard, primary: &[SaveDepotId]) -> Result<Vec<u8>, Error> {
        Ok(card.project(primary)?.0)
    }
}
