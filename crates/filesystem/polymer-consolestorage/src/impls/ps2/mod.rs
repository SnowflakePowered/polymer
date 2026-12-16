mod dirent;
mod psu;
mod raw;

use std::borrow::Cow;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use encoding_rs::SHIFT_JIS;
use futures::StreamExt;
use jiff::Timestamp;

pub(crate) use self::psu::Save as IconSaveContainer;
use self::psu::Save;
use crate::impls::SonyProductCode;
use crate::impls::memorycard::{
    CanonicalMemoryCard, FolderCodecStorage, MemoryCardCodec, RawMemoryCardImage, SAVE_ROOT,
    WriteBack, WriteBackEntry,
};
use crate::savegame::{
    Package, SaveBlob, SaveBlobStream, SaveDepotId, SaveDescriptor, icons::IconSave,
    icons::SaveIcon,
};
use crate::savegroups::{PS2_SAVE_GROUPS, TARGET_CAPACITY_PERCENT};
use crate::{
    BoxFuture, EntryKind, Error, FolderBuild, FolderCodec, FolderFiles, FolderSave, MemoryCardView,
    Reconcile, Storage,
};

const CAPACITY_BLOCKS: u32 = 1024;
const PRODUCT_CODE_SIZE: usize = 12;

type DecodedSaves<'a> = Vec<(Vec<u8>, Option<Save<'a>>)>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SaveDataHandle {
    name: Vec<u8>,
}

impl SaveDataHandle {
    fn from_name(name: &[u8]) -> Option<Self> {
        (!name.is_empty()
            && name.len() <= 32
            && !name.contains(&0)
            && !matches!(name, b"." | b".."))
        .then(|| Self {
            name: name.to_vec(),
        })
    }

    fn display_name(&self) -> Cow<'_, str> {
        SHIFT_JIS.decode_without_bom_handling(&self.name).0
    }

    fn file_name(&self) -> String {
        let plain = self.name.is_ascii()
            && !matches!(self.name.first(), Some(b'.' | b'~'))
            && !matches!(self.name.last(), Some(b'.' | b' '))
            && self
                .name
                .iter()
                .all(|byte| *byte >= 0x20 && !b"<>:\"/\\|?*".contains(byte));
        let reserved = if plain {
            let uppercase = String::from_utf8_lossy(&self.name).to_ascii_uppercase();
            matches!(uppercase.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                || uppercase
                    .strip_prefix("COM")
                    .or_else(|| uppercase.strip_prefix("LPT"))
                    .is_some_and(|suffix| {
                        suffix.len() == 1 && matches!(suffix.as_bytes()[0], b'1'..=b'9')
                    })
        } else {
            false
        };
        if plain && !reserved {
            std::str::from_utf8(&self.name)
                .expect("an ASCII name is UTF-8")
                .to_owned()
        } else {
            const HEX: &[u8; 16] = b"0123456789abcdef";
            let mut encoded = String::with_capacity(1 + self.name.len() * 2);
            encoded.push('~');
            for byte in &self.name {
                encoded.push(HEX[(byte >> 4) as usize] as char);
                encoded.push(HEX[(byte & 0x0f) as usize] as char);
            }
            encoded
        }
    }

    fn path(&self) -> String {
        format!("{SAVE_ROOT}/{}.{}", self.file_name(), psu::EXTENSION)
    }

    fn from_path(name: &str) -> Option<Self> {
        let stem = name.strip_suffix(".psu")?;
        let handle = if let Some(hex) = stem.strip_prefix('~') {
            if hex.is_empty() || hex.len() % 2 != 0 || !hex.is_ascii() {
                return None;
            }
            let bytes = hex.as_bytes();
            let mut name = Vec::with_capacity(bytes.len() / 2);
            for pair in bytes.as_chunks::<2>().0 {
                let nibble = |byte| match byte {
                    b'0'..=b'9' => Some(byte - b'0'),
                    b'a'..=b'f' => Some(byte - b'a' + 10),
                    _ => None,
                };
                name.push((nibble(pair[0])? << 4) | nibble(pair[1])?);
            }
            Self::from_name(&name)?
        } else {
            if !stem.is_ascii() {
                return None;
            }
            Self::from_name(stem.as_bytes())?
        };
        (handle.file_name() == stem).then_some(handle)
    }

    fn depot_id(&self) -> SaveDepotId {
        let product_code = self.name.get(..PRODUCT_CODE_SIZE).unwrap_or(&self.name);
        SonyProductCode::new(product_code)
            .expect("a PlayStation 2 save has a product-code native name")
            .into()
    }
}

pub struct Playstation2;

/// A canonical, filesystem-backed PlayStation 2 memory card.
///
/// The storage contains only console-visible saves under `card/`. Emulator-specific
/// files and raw filesystem structures are materialized by [`MemoryCard::view`].
pub type Playstation2MemoryCard = CanonicalMemoryCard<Playstation2>;

impl Playstation2MemoryCard {
    fn read_save(&self, handle: &SaveDataHandle) -> Result<Save<'static>, Error> {
        let path = handle.path();
        let bytes = self.read_file(&path)?;
        let save = Save::new(bytes).map_err(|error| Error::MalformedMetadata {
            file: path.clone(),
            reason: error.to_string(),
        })?;
        if save.name_bytes() != handle.name {
            return Err(Error::MalformedMetadata {
                file: path,
                reason: format!(
                    "PSU contains save `{}` instead of `{}`",
                    save.name(),
                    handle.display_name()
                ),
            });
        }
        Ok(save)
    }

    fn projection_order(
        &self,
        primary: &HashSet<u64>,
        grouped: &HashSet<u64>,
    ) -> Vec<SaveDataHandle> {
        let mut saves = Playstation2::saves(self);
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

    fn project_saves(
        &self,
        primary: &[SaveDepotId],
        capacity_blocks: u32,
    ) -> Result<Vec<Save<'static>>, Error> {
        let primary_ids = primary.iter().map(|id| id.0).collect::<HashSet<_>>();
        let grouped_ids = PS2_SAVE_GROUPS.members(primary);
        let target_blocks = capacity_blocks * TARGET_CAPACITY_PERCENT / 100;
        let mut projected = Vec::<Save<'static>>::new();
        for handle in self.projection_order(&primary_ids, &grouped_ids) {
            let save = self.read_save(&handle)?;
            let id = handle.depot_id().0;
            let preferred = primary_ids.contains(&id) || grouped_ids.contains(&id);
            projected.push(save);
            if !raw::card::MemoryCard::fits(capacity_blocks, &projected)? {
                projected.pop();
                if primary_ids.contains(&id) {
                    return Err(Error::Unsupported(format!(
                        "primary PlayStation 2 save `{}` does not fit the requested card capacity",
                        handle.display_name()
                    )));
                }
            } else if !preferred && !raw::card::MemoryCard::fits(target_blocks, &projected)? {
                projected.pop();
            }
        }
        Ok(projected)
    }

    fn write_back<'a>(&self, names: impl IntoIterator<Item = &'a [u8]>) -> WriteBack<Vec<u8>> {
        WriteBack::new(
            self.storage.clone(),
            names
                .into_iter()
                .map(|name| (name.to_vec(), Self::save_paths(name))),
        )
    }

    fn save_paths(name: &[u8]) -> Vec<String> {
        SaveDataHandle::from_name(name)
            .map(|handle| handle.path())
            .into_iter()
            .collect()
    }

    fn reconcile(write_back: &WriteBack<Vec<u8>>, decoded: DecodedSaves<'_>) -> Result<(), Error> {
        let entries = decoded
            .iter()
            .map(|(name, save)| WriteBackEntry {
                identity: name.clone(),
                paths: Self::save_paths(name),
                contents: save
                    .as_ref()
                    .map(|save| vec![Cow::Borrowed(save.as_bytes())]),
            })
            .collect::<Vec<_>>();
        write_back.pass(&entries)
    }

    fn validate_capacity(capacity_blocks: u32) -> Result<(), Error> {
        match capacity_blocks {
            1024 | 2048 | 4096 | 8192 => Ok(()),
            _ => Err(Error::Unsupported(format!(
                "PlayStation 2 cards support 1024, 2048, 4096, or 8192 blocks, not {capacity_blocks}"
            ))),
        }
    }
}

impl MemoryCardCodec for Playstation2 {
    type Save = SaveDataHandle;

    type Fingerprint = Vec<(String, u64, Timestamp)>;

    const PLATFORM: &'static str = "SONY_PS2";

    const RAW_RECONCILE_NAME: &'static str = "ps2-memory-card";

    const NAME: &'static str = "PlayStation 2";

    const DEBUG_NAME: &'static str = "Playstation2MemoryCard";

    const SETTLE: Duration = Duration::from_millis(50);

    fn saves(card: &Playstation2MemoryCard) -> Vec<SaveDataHandle> {
        let Ok(entries) = card.storage.read_dir(SAVE_ROOT, false) else {
            return Vec::new();
        };
        let mut saves = entries
            .filter(|entry| entry.metadata.kind == EntryKind::File)
            .filter_map(|entry| SaveDataHandle::from_path(&entry.name))
            .collect::<Vec<_>>();
        saves.sort_by(|left, right| left.name.cmp(&right.name));
        saves
    }

    fn depot_id(save: &SaveDataHandle) -> SaveDepotId {
        save.depot_id()
    }

    fn infer_save_depot(package: &Package) -> SaveDepotId {
        let serial = package
            .serial()
            .expect("a PlayStation 2 package must expose a product serial");
        SonyProductCode::depot_id_from_serial(serial)
    }

    fn describe_save(
        card: &Playstation2MemoryCard,
        save: &SaveDataHandle,
    ) -> Result<SaveDescriptor, Error> {
        let timestamp = card
            .storage
            .metadata(&save.path())
            .map(|metadata| metadata.mtime)
            .unwrap_or_else(|_| Timestamp::now());
        let title = card.read_save(save)?.title();
        Ok(SaveDescriptor {
            id: save.depot_id(),
            title: title.unwrap_or_else(|| save.display_name().into_owned()),
            description: save.display_name().into_owned(),
            timestamp,
            root_path: save.path(),
        })
    }

    fn read_icon(
        card: &Playstation2MemoryCard,
        save: &SaveDataHandle,
    ) -> Result<Option<SaveIcon>, Error> {
        Ok(card.read_save(save)?.read_icon())
    }

    fn blobs(card: &Playstation2MemoryCard, save: SaveDataHandle) -> Result<Vec<SaveBlob>, Error> {
        let path = save.path();
        let bytes = card.read_file(&path)?;
        Ok(vec![SaveBlob {
            target_path: PathBuf::from(path),
            blake3: *blake3::hash(&bytes).as_bytes(),
            bytes,
        }])
    }

    fn snapshot(card: &Playstation2MemoryCard, saves: &[SaveDepotId]) -> Self::Fingerprint {
        let selected = if saves.is_empty() {
            None
        } else {
            Some(saves.iter().map(|id| id.0).collect::<HashSet<_>>())
        };
        let mut snapshot = Vec::new();
        for save in Self::saves(card) {
            if selected
                .as_ref()
                .is_some_and(|ids| !ids.contains(&save.depot_id().0))
            {
                continue;
            }
            if let Ok(metadata) = card.storage.metadata(&save.path()) {
                snapshot.push((save.path(), metadata.len, metadata.mtime));
            }
        }
        snapshot.sort_by(|left, right| left.0.cmp(&right.0));
        snapshot
    }

    fn install_save<'a>(
        card: &'a Playstation2MemoryCard,
        blobs: SaveBlobStream<'a>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>> {
        Box::pin(async move {
            let mut blobs = blobs;
            let mut installed = None::<SaveDepotId>;
            let mut representative = None;
            while let Some(blob) = blobs.next().await {
                let target = blob.target_path.to_string_lossy().replace('\\', "/");
                let relative = Path::new(&target)
                    .strip_prefix(SAVE_ROOT)
                    .ok()
                    .filter(|path| path.components().count() == 1)
                    .and_then(|path| path.file_name())
                    .and_then(|name| name.to_str())
                    .and_then(SaveDataHandle::from_path)
                    .ok_or_else(|| Error::InvalidPath(target.clone()))?;
                if installed.is_some_and(|installed| installed != relative.depot_id()) {
                    return Err(Error::Unsupported(
                        "a PlayStation 2 save install may contain only one depot".to_owned(),
                    ));
                }
                let parsed =
                    Save::new(blob.bytes.as_slice()).map_err(|error| Error::MalformedMetadata {
                        file: target.clone(),
                        reason: error.to_string(),
                    })?;
                if parsed.name_bytes() != relative.name {
                    return Err(Error::MalformedMetadata {
                        file: target,
                        reason: format!("PSU contains save `{}`", parsed.name()),
                    });
                }
                card.storage
                    .install_verified_blob(blob.bytes, blob.blake3, &target)
                    .await?;
                installed = Some(relative.depot_id());
                representative.get_or_insert(relative);
            }
            let save = representative.ok_or(Error::InstallIncomplete)?;
            Self::describe_save(card, &save)
        })
    }

    fn reconcile(
        card: &Playstation2MemoryCard,
        primary: &[SaveDepotId],
    ) -> Result<Reconcile, Error> {
        Playstation2MemoryCard::validate_capacity(CAPACITY_BLOCKS)?;
        let projected = card.project_saves(primary, CAPACITY_BLOCKS)?;
        let write_back = card.write_back(projected.iter().map(Save::name_bytes));
        Ok(Arc::new(move |bytes| {
            let Ok(image) = raw::card::MemoryCard::new(bytes, CAPACITY_BLOCKS) else {
                return Ok(());
            };
            let Ok(decoded) = image.lenient_saves() else {
                return Ok(());
            };
            Playstation2MemoryCard::reconcile(&write_back, decoded)
        }))
    }

    fn codec_view(
        card: &Playstation2MemoryCard,
        primary: &[SaveDepotId],
        codec: Arc<dyn FolderCodec>,
    ) -> Result<MemoryCardView, Error> {
        Playstation2MemoryCard::validate_capacity(CAPACITY_BLOCKS)?;
        let saves = card.project_saves(primary, CAPACITY_BLOCKS)?;
        let write_back = card.write_back(saves.iter().map(Save::name_bytes));
        let input = FolderBuild {
            context: FolderFiles::from([(
                "superblock".to_owned(),
                raw::card::MemoryCard::formatted_superblock(CAPACITY_BLOCKS)?.into(),
            )]),
            saves: saves
                .iter()
                .map(|save| FolderSave::Playstation2(save.to_folder()))
                .collect(),
        };
        let storage = FolderCodecStorage::new(codec, input, move |split| {
            if !split.context.get("superblock").is_some_and(|superblock| {
                raw::card::MemoryCard::validate_superblock(superblock, CAPACITY_BLOCKS).is_ok()
            }) {
                return Ok(());
            }
            let decoded = split
                .entries
                .into_iter()
                .map(|entry| {
                    let save = match entry.save {
                        Some(FolderSave::Playstation2(save)) if save.name == entry.name => {
                            Save::from_folder(&save).ok()
                        }
                        _ => None,
                    };
                    (SHIFT_JIS.encode(&entry.name).0.into_owned(), save)
                })
                .collect();
            Playstation2MemoryCard::reconcile(&write_back, decoded)
        })?;
        MemoryCardView::new(
            Arc::new(crate::ReconcileStorage::new(
                storage,
                "polymer-ps2-codec-writeback",
            )?),
            "",
        )
    }

    fn raw_image(card: &Playstation2MemoryCard, primary: &[SaveDepotId]) -> Result<Vec<u8>, Error> {
        let saves = card.project_saves(primary, CAPACITY_BLOCKS)?;
        Ok(raw::card::MemoryCard::format(
            CAPACITY_BLOCKS,
            &saves,
            true,
        )?)
    }
}
