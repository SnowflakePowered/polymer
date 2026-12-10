mod raw;
pub mod vmi;
pub mod vms;

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use jiff::Timestamp;

use self::vmi::Vmi;
use self::vms::Save;
use crate::impls::DreamcastProductId;
use crate::impls::memorycard::{
    CanonicalMemoryCard, MemoryCardCodec, RawMemoryCardImage, SAVE_ROOT, WriteBack, WriteBackEntry,
};
use crate::savegame::{
    Package, SaveBlob, SaveBlobStream, SaveDepotId, SaveDescriptor, icons::IconSave,
    icons::SaveIcon,
};
use crate::savegroups::{DREAMCAST_SAVE_GROUPS, TARGET_CAPACITY_PERCENT};
use crate::{BoxFuture, EntryKind, Error, MemoryCard, MemoryCardView, Reconcile, Storage};

pub struct Dreamcast;

pub type DreamcastMemoryCard = CanonicalMemoryCard<Dreamcast>;

impl DreamcastMemoryCard {
    fn product_path(product: DreamcastProductId) -> String {
        format!("{SAVE_ROOT}/{product}")
    }

    fn save_paths(product: DreamcastProductId, save: &Save<'_>) -> (String, String) {
        Self::vmi_paths(product, save.vmi())
    }

    fn vmi_paths(product: DreamcastProductId, vmi: &Vmi<'_>) -> (String, String) {
        let root = Self::product_path(product);
        let resource = vmi.resource_stem();
        (
            format!("{root}/{resource}.vmi"),
            format!("{root}/{resource}.vms"),
        )
    }

    fn project(
        &self,
        primary: &[SaveDepotId],
    ) -> Result<(DreamcastProductId, Vec<(DreamcastProductId, Save<'static>)>), Error> {
        let primary = primary
            .iter()
            .copied()
            .map(|id| {
                DreamcastProductId::try_from(id).map_err(|_| {
                    Error::Unsupported(
                        "a Dreamcast primary must be a Dreamcast product ID".to_owned(),
                    )
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mounted_product = primary.first().copied().ok_or_else(|| {
            Error::Unsupported("a Dreamcast projection requires a primary game".to_owned())
        })?;
        let mut required = primary
            .iter()
            .copied()
            .map(SaveDepotId::from)
            .map(|id| id.0)
            .collect::<HashSet<_>>();
        required.extend(
            DREAMCAST_SAVE_GROUPS.members(
                &primary
                    .iter()
                    .copied()
                    .map(SaveDepotId::from)
                    .collect::<Vec<_>>(),
            ),
        );
        let mut groups = BTreeMap::<DreamcastProductId, Vec<Save<'static>>>::new();
        for (product, save) in Dreamcast::saves(self) {
            groups.entry(product).or_default().push(save);
        }

        let mut groups = groups.into_iter().collect::<Vec<_>>();
        groups.sort_by_key(|(product, _)| {
            (!required.contains(&SaveDepotId::from(*product).0), *product)
        });
        let target = raw::card::USER_BLOCKS * TARGET_CAPACITY_PERCENT / 100;
        let mut blocks = 0u32;
        let mut entries = 0usize;
        let mut identities = HashSet::new();
        let mut projected = Vec::new();
        for (product, saves) in groups {
            let preferred = required.contains(&SaveDepotId::from(product).0);
            let group_blocks = saves
                .iter()
                .map(|save| u32::try_from(save.block_count()).unwrap())
                .sum::<u32>();
            let group_identities = saves.iter().map(Save::identity).collect::<HashSet<_>>();
            let duplicate = group_identities.len() != saves.len()
                || group_identities
                    .iter()
                    .any(|identity| identities.contains(identity));
            let fits = blocks + group_blocks <= raw::card::USER_BLOCKS
                && entries + saves.len() <= raw::card::USER_BLOCKS as usize;
            if preferred && (!fits || duplicate) {
                return Err(Error::Unsupported(
                    "the required Dreamcast save groups do not fit on one VMU".to_owned(),
                ));
            }
            if !fits || duplicate || (!preferred && blocks + group_blocks > target) {
                continue;
            }
            blocks += group_blocks;
            entries += saves.len();
            identities.extend(group_identities);
            projected.extend(saves.into_iter().map(|save| (product, save)));
        }
        Ok((mounted_product, projected))
    }

    fn reconcile(
        write_back: &WriteBack<[u8; 12]>,
        primary: DreamcastProductId,
        originals: &HashMap<[u8; 12], (DreamcastProductId, Vmi<'static>)>,
        saves: &[([u8; 12], Option<Save<'_>>)],
    ) -> Result<(), Error> {
        let entries = saves
            .iter()
            .map(|(identity, save)| {
                let canonical = save.as_ref().and_then(|save| {
                    let (product, vmi) = match originals.get(identity) {
                        Some((product, original)) => {
                            (*product, original.updated_from(save.vmi()).ok()?)
                        }
                        None => (primary, save.vmi().clone().into_owned()),
                    };
                    Save::from_parts(vmi, save.vms())
                        .ok()
                        .map(|canonical| (product, canonical, save.vms()))
                });
                let paths = canonical
                    .iter()
                    .flat_map(|(product, save, _)| {
                        let (vmi_path, vms_path) = Self::save_paths(*product, save);
                        [vms_path, vmi_path]
                    })
                    .collect();
                WriteBackEntry {
                    identity: *identity,
                    paths,
                    contents: canonical.map(|(_, save, vms)| {
                        vec![
                            Cow::Borrowed(vms),
                            Cow::Owned(save.vmi().as_bytes().to_vec()),
                        ]
                    }),
                }
            })
            .collect::<Vec<_>>();
        write_back.pass(&entries)
    }

    fn write_save(&self, product: DreamcastProductId, save: &Save<'_>) -> Result<(), Error> {
        let (vmi_path, vms_path) = Self::save_paths(product, save);
        self.storage.write_if_changed(&vms_path, save.vms())?;
        self.storage
            .write_if_changed(&vmi_path, save.vmi().as_bytes())
    }
}

impl From<vmi::ParseError> for Error {
    fn from(error: vmi::ParseError) -> Self {
        Self::MalformedMetadata {
            file: "Dreamcast VMI".to_owned(),
            reason: error.to_string(),
        }
    }
}

impl From<vms::ParseError> for Error {
    fn from(error: vms::ParseError) -> Self {
        Self::MalformedMetadata {
            file: "Dreamcast VMS".to_owned(),
            reason: error.to_string(),
        }
    }
}

impl From<raw::card::ParseError> for Error {
    fn from(error: raw::card::ParseError) -> Self {
        Self::MalformedMetadata {
            file: "Dreamcast VMU".to_owned(),
            reason: error.to_string(),
        }
    }
}

impl MemoryCardCodec for Dreamcast {
    type Save = (DreamcastProductId, Save<'static>);

    type Fingerprint = Vec<([u8; 12], [Option<(u64, Timestamp)>; 2])>;

    const PLATFORM: &'static str = "SEGA_DC";

    const RAW_RECONCILE_NAME: &'static str = "dreamcast-vmu";

    const NAME: &'static str = "Dreamcast";

    const DEBUG_NAME: &'static str = "DreamcastMemoryCard";

    const SETTLE: Duration = Duration::from_millis(100);

    fn saves(card: &DreamcastMemoryCard) -> Vec<(DreamcastProductId, Save<'static>)> {
        let Ok(products) = card.storage.read_dir(SAVE_ROOT, false) else {
            return Vec::new();
        };
        let mut saves = Vec::new();
        for product_entry in products.filter(|entry| entry.metadata.kind == EntryKind::Directory) {
            let Some(product) = DreamcastProductId::new(product_entry.name.as_bytes()) else {
                continue;
            };
            let Ok(entries) = card.storage.read_dir(&product_entry.path, false) else {
                continue;
            };
            for entry in entries.filter(|entry| {
                entry.metadata.kind == EntryKind::File
                    && entry.name.to_ascii_lowercase().ends_with(".vmi")
            }) {
                let stem = &entry.name[..entry.name.len() - 4];
                let vms_path = format!("{}/{stem}.vms", product_entry.path);
                let parsed = card.read_file(&entry.path).and_then(|vmi| {
                    Save::new(vmi, card.read_file(&vms_path)?).map_err(Error::from)
                });
                if let Ok(save) = parsed
                    && save.vmi().resource_stem().eq_ignore_ascii_case(stem)
                {
                    saves.push((product, save));
                }
            }
        }
        saves.sort_by(|(left_product, left), (right_product, right)| {
            left_product
                .cmp(right_product)
                .then_with(|| left.vmi().resource_name().cmp(right.vmi().resource_name()))
        });
        saves
    }

    fn depot_id((product, _): &(DreamcastProductId, Save<'static>)) -> SaveDepotId {
        (*product).into()
    }

    fn infer_save_depot(package: &Package) -> SaveDepotId {
        DreamcastProductId::new(
            package
                .serial()
                .expect("a Dreamcast package must expose a product ID")
                .as_bytes(),
        )
        .expect("a Dreamcast package contains a valid ten-byte product ID")
        .into()
    }

    fn describe_save(
        card: &DreamcastMemoryCard,
        (product, save): &(DreamcastProductId, Save<'static>),
    ) -> Result<SaveDescriptor, Error> {
        let header = save.header()?;
        let title = match header.long_description() {
            title if !title.is_empty() => title,
            _ => header.short_description(),
        };
        let (vmi_path, _) = DreamcastMemoryCard::save_paths(*product, save);
        let timestamp = card
            .storage
            .metadata(&vmi_path)
            .map(|metadata| metadata.mtime)
            .unwrap_or_else(|_| Timestamp::now());
        Ok(SaveDescriptor {
            id: (*product).into(),
            title: title.into_owned(),
            description: String::from_utf8_lossy(header.application_id())
                .trim_end_matches(['\0', ' '])
                .to_owned(),
            timestamp,
            root_path: DreamcastMemoryCard::product_path(*product),
        })
    }

    fn read_icon(
        _card: &DreamcastMemoryCard,
        (_, save): &(DreamcastProductId, Save<'static>),
    ) -> Result<Option<SaveIcon>, Error> {
        Ok(save.read_icon())
    }

    fn blocks(
        _card: &DreamcastMemoryCard,
        saves: &[(DreamcastProductId, Save<'static>)],
    ) -> Result<Option<u64>, Error> {
        Ok(Some(
            saves
                .iter()
                .map(|(_, save)| save.block_count() as u64)
                .sum(),
        ))
    }

    fn blobs(
        _card: &DreamcastMemoryCard,
        (product, save): (DreamcastProductId, Save<'static>),
    ) -> Result<Vec<SaveBlob>, Error> {
        let (vmi_path, vms_path) = DreamcastMemoryCard::save_paths(product, &save);
        Ok([(vmi_path, save.vmi().as_bytes()), (vms_path, save.vms())]
            .into_iter()
            .map(|(target_path, bytes)| SaveBlob {
                target_path: PathBuf::from(target_path),
                blake3: *blake3::hash(bytes).as_bytes(),
                bytes: bytes.to_vec(),
            })
            .collect())
    }

    fn snapshot(card: &DreamcastMemoryCard, selected: &[SaveDepotId]) -> Self::Fingerprint {
        let selected = selected.iter().map(|id| id.0).collect::<HashSet<_>>();
        Self::saves(card)
            .into_iter()
            .filter(|(product, _)| {
                selected.is_empty() || selected.contains(&SaveDepotId::from(*product).0)
            })
            .map(|(product, save)| {
                let (vmi_path, vms_path) = DreamcastMemoryCard::save_paths(product, &save);
                let metadata = |path| {
                    card.storage
                        .metadata(path)
                        .ok()
                        .map(|metadata| (metadata.len, metadata.mtime))
                };
                (save.identity(), [metadata(&vmi_path), metadata(&vms_path)])
            })
            .collect()
    }

    fn install_save<'a>(
        card: &'a DreamcastMemoryCard,
        blobs: SaveBlobStream<'a>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>> {
        Box::pin(async move {
            let mut blobs = blobs;
            let mut product = None;
            let mut pairs = BTreeMap::<String, (Option<Vec<u8>>, Option<Vec<u8>>)>::new();
            while let Some(blob) = blobs.next().await {
                if *blake3::hash(&blob.bytes).as_bytes() != blob.blake3 {
                    return Err(Error::IntegrityMatchFailed {
                        failed: blob.target_path.to_string_lossy().into_owned(),
                    });
                }
                let path = blob.target_path.to_string_lossy().replace('\\', "/");
                let parts = path.split('/').collect::<Vec<_>>();
                if parts.len() != 3 || parts[0] != SAVE_ROOT {
                    return Err(Error::InvalidPath(path));
                }
                let candidate = DreamcastProductId::new(parts[1].as_bytes())
                    .ok_or_else(|| Error::InvalidPath(path.clone()))?;
                if product.is_some_and(|product| product != candidate) {
                    return Err(Error::Unsupported(
                        "a Dreamcast save install may contain only one product ID".to_owned(),
                    ));
                }
                product = Some(candidate);
                let (stem, extension) = parts[2]
                    .rsplit_once('.')
                    .ok_or_else(|| Error::InvalidPath(path.clone()))?;
                let pair = pairs.entry(stem.to_owned()).or_default();
                match extension.to_ascii_lowercase().as_str() {
                    "vmi" if pair.0.is_none() => pair.0 = Some(blob.bytes),
                    "vms" if pair.1.is_none() => pair.1 = Some(blob.bytes),
                    _ => return Err(Error::InvalidPath(path)),
                }
            }
            let product = product.ok_or(Error::InstallIncomplete)?;
            let mut representative = None;
            for (stem, (vmi, vms)) in pairs {
                let save = Save::new(
                    vmi.ok_or(Error::InstallIncomplete)?,
                    vms.ok_or(Error::InstallIncomplete)?,
                )?;
                if !save.vmi().resource_stem().eq_ignore_ascii_case(&stem) {
                    return Err(Error::InvalidPath(stem));
                }
                card.write_save(product, &save)?;
                representative.get_or_insert(save);
            }
            Self::describe_save(
                card,
                &(product, representative.ok_or(Error::InstallIncomplete)?),
            )
        })
    }

    fn reconcile(card: &DreamcastMemoryCard, primary: &[SaveDepotId]) -> Result<Reconcile, Error> {
        let (mounted_product, projected) = card.project(primary)?;
        let originals = projected
            .iter()
            .map(|(product, save)| (save.identity(), (*product, save.vmi().clone().into_owned())))
            .collect::<HashMap<_, _>>();
        let write_back = WriteBack::new(
            card.storage.clone(),
            originals.iter().map(|(identity, (product, vmi))| {
                let (vmi_path, vms_path) = DreamcastMemoryCard::vmi_paths(*product, vmi);
                (*identity, vec![vms_path, vmi_path])
            }),
        );
        Ok(Arc::new(move |bytes| {
            let Ok(image) = raw::card::VmuMemory::new(bytes, raw::card::USER_BLOCKS) else {
                return Ok(());
            };
            let Ok(saves) = image.lenient_saves() else {
                return Ok(());
            };
            DreamcastMemoryCard::reconcile(&write_back, mounted_product, &originals, &saves)
        }))
    }

    fn view(
        card: &DreamcastMemoryCard,
        primary: &[SaveDepotId],
        format: &str,
    ) -> Result<MemoryCardView, Error> {
        if format != "raw" {
            return Err(Error::Unsupported(format!(
                "Dreamcast memory cards do not support the '{format}' format"
            )));
        }
        card.raw_view(primary)
    }

    fn raw_image(card: &DreamcastMemoryCard, primary: &[SaveDepotId]) -> Result<Vec<u8>, Error> {
        let (_, projected) = card.project(primary)?;
        let saves = projected
            .iter()
            .map(|(_, save)| Save::new(save.vmi().as_bytes(), save.vms()))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(raw::card::VmuMemory::empty(raw::card::USER_BLOCKS)?.with_saves(saves)?)
    }
}
