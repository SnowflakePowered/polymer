use std::io::BufReader;
use std::sync::Arc;

use async_trait::async_trait;
use futures::StreamExt;

use crate::impls::NintendoTitleId;
use crate::impls::wiiu::xml;
use crate::keys::{KeyDescription, KeyReader, KeyRecord};
use crate::nand::{CanonicalNand, NandLayout};
use crate::savegame::icons::{IconSave, SaveIcon};
use crate::savegame::{
    DirectorySaveLayout, DirectorySaveRepo, Package, SaveBlobStream, SaveDepotId, SaveDescriptor,
};
use crate::structure::StructureEntry;
use crate::{
    Error, KeyProjection, KeyStoreStorage, MountableStorage, Permissions, PermissionsTable,
    Storage, VersionedStorage, VolumeStorage, structure,
};

const COUNTRY_FILE: &str = include_str!("./static/country.txt");
const LANGUAGE_FILE: &str = include_str!("./static/language.txt");
const SAVE_ROOT: &str = "usr/save";

const LAYOUT: PermissionsTable = PermissionsTable::new(&[
    ("", Permissions::READ_WRITE_EXECUTE),
    ("sys", Permissions::READ_EXECUTE),
    ("usr/title", Permissions::READ_EXECUTE),
    ("usr/save", Permissions::READ_WRITE_EXECUTE),
]);

struct WiiUTickets {
    storage: Arc<dyn VolumeStorage>,
}

impl WiiUTickets {
    fn title_root(&self, id: &str) -> Option<(u64, String)> {
        let title_id = u64::from_str_radix(id, 16).ok()?;
        let root = format!("usr/title/{:08x}/{:08x}", title_id >> 32, title_id as u32);
        self.storage.exists(&root).then_some((title_id, root))
    }
}

impl KeyProjection for WiiUTickets {
    fn path(&self, key: &KeyDescription) -> Option<String> {
        self.title_root(&key.identity.id)
            .map(|(_, root)| format!("{root}/code/title.tik"))
    }

    fn len(&self, key: &KeyDescription) -> u64 {
        self.title_root(&key.identity.id)
            .map_or(0, |(title_id, _)| {
                super::ticket::WiiUTicket::synthesized_len(title_id)
            })
    }

    fn render(&self, key: &KeyRecord) -> Result<Vec<u8>, Error> {
        let (title_id, root) = self
            .title_root(&key.identity.id)
            .ok_or_else(|| Error::not_found(&key.identity.id))?;
        let path = format!("{root}/meta/meta.xml");
        let meta: xml::MetaXml =
            xml::read_from(BufReader::new(self.storage.open_read(&path)?), &path)?;
        let version = match meta.title_version.text.trim() {
            "" => 0,
            value => value
                .parse::<u16>()
                .map_err(|_| Error::malformed(&path, "invalid title version"))?,
        };
        super::ticket::WiiUTicket::synthesize(title_id, version, &key.bytes)
    }
}

pub struct WiiULayout;

pub type WiiUNand = CanonicalNand<WiiULayout>;

#[async_trait]
impl NandLayout for WiiULayout {
    type SaveLayout = WiiUSaveLayout;

    const PLATFORM: &'static str = "NINTENDO_WIIU";
    const DEFAULT_DEVICE: &'static str = "mlc";
    const NAME: &'static str = "Wii U";
    const STRUCTURE: &'static [StructureEntry<'static>] = structure![
        "sys/",
        "sys/title/0005001b/1005c000/content/country.txt": COUNTRY_FILE.as_bytes(),
        "sys/title/0005001b/1005c000/content/language.txt": LANGUAGE_FILE.as_bytes(),
        "usr/",
        "usr/title/00050000/",
        "usr/title/0005000c/",
        "usr/title/0005000e/",
    ];

    crate::nand::nand_depots!(super::depots::WiiUMetaXmlDepot);

    fn permissions(path: &str) -> Permissions {
        LAYOUT.get(path)
    }

    fn addon_title(package: &Package) -> Option<String> {
        let id = u64::from_str_radix(package.title_id()?.trim_start_matches("0x"), 16).ok()?;
        Some(super::depots::WiiUMetaXmlDepot::component(id).title)
    }

    async fn compose_keys(
        storage: &Arc<dyn VolumeStorage>,
        keys: Arc<dyn KeyReader>,
    ) -> Result<Option<Arc<dyn MountableStorage>>, Error> {
        let tickets = WiiUTickets {
            storage: storage.clone(),
        };
        Ok(Some(Arc::new(KeyStoreStorage::new(keys, tickets).await?)))
    }
}

trait WiiUSaveId {
    fn from_save_path(path: &str) -> Option<Self>
    where
        Self: Sized;

    fn save_root(&self) -> String;

    fn is_canonical(&self) -> bool;
}

impl WiiUSaveId for SaveDepotId {
    fn from_save_path(path: &str) -> Option<Self> {
        let rest = path.strip_prefix(SAVE_ROOT)?.trim_start_matches('/');
        let mut parts = rest.split('/');
        let high = u32::from_str_radix(parts.next()?, 16).ok()?;
        let low = u32::from_str_radix(parts.next()?, 16).ok()?;
        Some(NintendoTitleId::new_from_parts(high, low).into())
    }

    fn save_root(&self) -> String {
        let SaveDepotId(title_id) = self;
        format!(
            "{SAVE_ROOT}/{:08x}/{:08x}",
            (title_id >> 32) as u32 & !0xC,
            *title_id as u32
        )
    }

    fn is_canonical(&self) -> bool {
        let SaveDepotId(title_id) = self;
        (title_id >> 32) as u32 & 0xC == 0
    }
}

pub struct WiiUSaveLayout;

pub type WiiUSaveRepo = DirectorySaveRepo<WiiUSaveLayout>;

pub(crate) struct Save<'a> {
    pub(crate) storage: &'a dyn Storage,
    pub(crate) root: String,
}

impl WiiUSaveLayout {
    fn is_system_title(title_id: u64) -> bool {
        (title_id >> 32) as u8 & 0x10 != 0
    }
}

#[async_trait]
impl DirectorySaveLayout for WiiUSaveLayout {
    const PLATFORM: &'static str = WiiUNand::PLATFORM;
    const DEBUG_NAME: &'static str = "WiiUSaveRepo";

    async fn initialize(root: &VersionedStorage) -> Result<(), Error> {
        root.create_dir_all(SAVE_ROOT)?;
        root.create_dir_all("usr/save/00050010/1004a000/user/common/db")?;
        root.create_dir_all("usr/save/00050010/1004a100/user/common/db")?;
        root.create_dir_all("usr/save/00050010/1004a200/user/common/db")
    }

    fn claims(_root: &VersionedStorage, path: &str) -> bool {
        path == SAVE_ROOT || path.starts_with("usr/save/")
    }

    fn infer_save_depot(package: &Package) -> SaveDepotId {
        let title_id = package
            .title_id()
            .and_then(|title_id| u64::from_str_radix(title_id.trim_start_matches("0x"), 16).ok())
            .expect("a Wii U package must expose a hexadecimal title ID");
        NintendoTitleId::new(title_id).into()
    }

    fn enumerate_saves(root: &VersionedStorage) -> Result<Vec<SaveDescriptor>, Error> {
        if !root.exists(SAVE_ROOT) {
            return Ok(Vec::new());
        }
        let highs = root.read_dir(SAVE_ROOT, false)?;
        let mut ids = Vec::new();
        for high in highs {
            let Ok(high_bits) = u32::from_str_radix(&high.name, 16) else {
                continue;
            };
            if Self::is_system_title(u64::from(high_bits) << 32) {
                continue;
            }
            let path = format!("{SAVE_ROOT}/{}", high.name);
            if high.metadata.kind != crate::EntryKind::Directory {
                continue;
            };
            for low in root.read_dir(&path, false)? {
                if low.metadata.kind != crate::EntryKind::Directory {
                    continue;
                }
                if let Ok(low_bits) = u32::from_str_radix(&low.name, 16) {
                    let id: SaveDepotId =
                        NintendoTitleId::new((u64::from(high_bits) << 32) | u64::from(low_bits))
                            .into();
                    if id.is_canonical() {
                        ids.push(id);
                    }
                }
            }
        }
        ids.sort_by_key(|id| id.0);
        Self::describe_saves(root, ids)
    }

    fn export_roots(_root: &VersionedStorage, id: SaveDepotId) -> Result<Vec<String>, Error> {
        Ok(vec![id.save_root()])
    }

    fn describe_save(root: &VersionedStorage, id: SaveDepotId) -> Result<SaveDescriptor, Error> {
        let dir = id.save_root();
        let timestamp = DirectorySaveRepo::<Self>::latest_mtime_required(root, &dir)?;
        let meta: Option<xml::MetaXml> = root
            .open_read(&format!("{dir}/meta/meta.xml"))
            .ok()
            .and_then(|source| xml::read_from(BufReader::new(source), &dir).ok());
        let title = meta
            .as_ref()
            .map(|meta| meta.longname_en.0.clone())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| format!("{:016x}", id.0));
        let description = meta
            .as_ref()
            .map(|meta| meta.publisher_en.0.clone())
            .unwrap_or_default();
        Ok(SaveDescriptor {
            id,
            title,
            description,
            timestamp,
            root_path: dir,
        })
    }

    fn read_save_icon(root: &VersionedStorage, id: SaveDepotId) -> Result<Option<SaveIcon>, Error> {
        Ok(Save {
            storage: root,
            root: id.save_root(),
        }
        .read_icon())
    }

    async fn install_save(
        root: &VersionedStorage,
        _: crate::history::SaveTransaction<'_>,
        mut blobs: SaveBlobStream<'_>,
    ) -> Result<SaveDepotId, Error> {
        let mut id = None;
        while let Some(blob) = blobs.next().await {
            let target = blob.target_path.to_string_lossy().replace('\\', "/");
            root.install_verified_blob(blob.bytes, blob.blake3, &target)
                .await?;
            id = id.or_else(|| SaveDepotId::from_save_path(&target));
        }
        id.ok_or(Error::UnclaimedNand)
    }

    fn prepare_watch(root: &VersionedStorage, saves: &[SaveDepotId]) -> Result<(), Error> {
        for id in saves {
            root.create_dir_all(&id.save_root())?;
        }
        Ok(())
    }
}
