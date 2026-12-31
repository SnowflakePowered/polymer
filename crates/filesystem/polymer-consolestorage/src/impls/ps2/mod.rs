mod dirent;
mod psu;
mod raw;

use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;

use encoding_rs::SHIFT_JIS;
use jiff::Timestamp;

pub(crate) use self::psu::Save as IconSaveContainer;
use self::psu::Save;
use crate::impls::SonyProductCode;
use crate::impls::memorycard::{
    CanonicalMemoryCard, CardBudget, FolderCodecStorage, MemoryCardCodec, SAVE_ROOT, WriteBack,
    WriteBackEntry,
};
use crate::savegame::{
    Package, SaveBlob, SaveBlobStream, SaveDepotId, SaveDescriptor, icons::IconSave,
    icons::SaveIcon,
};
use crate::savegroups::PS2_SAVE_GROUPS;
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

    fn project_saves(
        &self,
        primary: &[SaveDepotId],
        capacity_blocks: u32,
    ) -> Result<Vec<Save<'static>>, Error> {
        let (primary_ids, grouped_ids) = CardBudget::tiers(primary, Some(&PS2_SAVE_GROUPS));
        let mut saves = Playstation2::saves(self);
        saves.sort_by_key(|save| {
            CardBudget::classify(save.depot_id().0, &primary_ids, &grouped_ids)
        });
        let loaded = saves
            .into_iter()
            .map(|handle| {
                let save = self.read_save(&handle)?;
                Ok((handle, save))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let packed = CardBudget::new(capacity_blocks as usize, None).pack_with(
            loaded,
            |(handle, _)| CardBudget::classify(handle.depot_id().0, &primary_ids, &grouped_ids),
            |projected, limit| {
                let saves = projected
                    .iter()
                    .map(|(_, save)| Save::new(save.as_bytes()))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|error| Error::MalformedMetadata {
                        file: "PlayStation 2 PSU".to_owned(),
                        reason: error.to_string(),
                    })?;
                Ok(raw::card::MemoryCard::fits(limit as u32, &saves)?)
            },
            |(handle, _)| {
                format!(
                    "primary PlayStation 2 save `{}` does not fit the requested card capacity",
                    handle.display_name()
                )
            },
        )?;
        Ok(packed.into_iter().map(|(_, save)| save).collect())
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

    fn reconcile_entry<'a>(
        name: Vec<u8>,
        save: Option<&'a Save<'a>>,
    ) -> WriteBackEntry<'a, Vec<u8>> {
        WriteBackEntry {
            paths: Self::save_paths(&name),
            identity: name,
            contents: save.map(|save| vec![Cow::Borrowed(save.as_bytes())]),
        }
    }

    fn reconcile(write_back: &WriteBack<Vec<u8>>, decoded: DecodedSaves<'_>) -> Result<(), Error> {
        let entries = decoded
            .iter()
            .map(|(name, save)| Self::reconcile_entry(name.clone(), save.as_ref()))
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

    type Fingerprint = Vec<(String, Option<(u64, Timestamp)>)>;

    const PLATFORM: &'static str = "SONY_PS2";
    const DEFAULT_DEVICE: &'static str = "mem1";

    const RAW_RECONCILE_NAME: &'static str = "ps2-memory-card";

    const NAME: &'static str = "PlayStation 2";

    const DEBUG_NAME: &'static str = "Playstation2MemoryCard";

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
        let path = save.path();
        let timestamp = card.modified(&path).unwrap_or_else(Timestamp::now);
        let title = card.read_save(save)?.title();
        Ok(SaveDescriptor {
            id: save.depot_id(),
            title: title.unwrap_or_else(|| save.display_name().into_owned()),
            description: save.display_name().into_owned(),
            timestamp,
            root_path: path,
        })
    }

    fn read_icon(
        card: &Playstation2MemoryCard,
        save: &SaveDataHandle,
    ) -> Result<Option<SaveIcon>, Error> {
        Ok(card.read_save(save)?.read_icon())
    }

    fn blobs(card: &Playstation2MemoryCard, save: SaveDataHandle) -> Result<Vec<SaveBlob>, Error> {
        card.single_file_blobs(save.path())
    }

    fn snapshot(card: &Playstation2MemoryCard, saves: &[SaveDepotId]) -> Self::Fingerprint {
        let mut snapshot = card.snapshot_paths(saves, SaveDataHandle::path, SaveDataHandle::path);
        snapshot.sort_by(|left, right| left.0.cmp(&right.0));
        snapshot
    }

    fn install_save<'a>(
        card: &'a Playstation2MemoryCard,
        _: crate::history::SaveTransaction<'a>,
        blobs: SaveBlobStream<'a>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>> {
        card.install_single_file(blobs, |target, bytes| {
            let relative = Path::new(target)
                .strip_prefix(SAVE_ROOT)
                .ok()
                .filter(|path| path.components().count() == 1)
                .and_then(|path| path.file_name())
                .and_then(|name| name.to_str())
                .and_then(SaveDataHandle::from_path)
                .ok_or_else(|| Error::InvalidPath(target.to_owned()))?;
            let parsed = Save::new(bytes).map_err(|error| Error::MalformedMetadata {
                file: target.to_owned(),
                reason: error.to_string(),
            })?;
            if parsed.name_bytes() != relative.name {
                return Err(Error::MalformedMetadata {
                    file: target.to_owned(),
                    reason: format!("PSU contains save `{}`", parsed.name()),
                });
            }
            Ok((relative, target.to_owned()))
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
            Playstation2MemoryCard::reconcile_raw::<_, raw::card::MemoryCard<'_>>(
                &write_back,
                bytes,
                CAPACITY_BLOCKS,
                |name, save| WriteBackEntry {
                    paths: Playstation2MemoryCard::save_paths(&name),
                    identity: name,
                    contents: save.map(|save| vec![Cow::Owned(save.as_bytes().to_vec())]),
                },
            )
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
