use std::marker::PhantomData;
use std::path::Path;

use async_trait::async_trait;
use orbis_unpkg::Psf;

use super::TitleId;
use super::metadata::SonyMetadata;
use crate::history::{AttachmentScope, SaveAttachmentKind};
use crate::savegame::icons::SaveIcon;
use crate::savegame::{
    DirectorySaveLayout, DirectorySaveRepo, Package, SaveBlobStream, SaveDepotId, SaveDescriptor,
};
use crate::{EntryKind, Error, Storage, VersionedStorage};

pub struct SaveSlot {
    pub description: String,
    pub icon: Option<String>,
}

#[async_trait]
pub trait SaveLayout: Send + Sync + 'static {
    const PLATFORM: &'static str;
    const PROFILE_ROOT: &'static str;
    const SAVE_ROOT: &'static str;
    const DEBUG_NAME: &'static str;
    const SUB_TITLE: &'static str;
    const DETAIL: &'static str;

    async fn initialize(_root: &VersionedStorage) -> Result<(), Error> {
        Ok(())
    }

    fn claims(path: &str) -> bool;

    fn package_id(package: &Package) -> Option<&str>;

    fn slot(_root: &VersionedStorage, _directory: &str) -> Option<SaveSlot> {
        None
    }

    fn app_root(_entrypoint: &Path) -> Option<&Path> {
        None
    }
}

pub struct SonySave<L>(PhantomData<fn() -> L>);

pub type SonySaveRepo<L> = DirectorySaveRepo<SonySave<L>>;

impl<L: SaveLayout> SonySave<L> {
    fn canonical_directories(root: &VersionedStorage, id: SaveDepotId) -> Vec<String> {
        let Ok(entries) = root.read_dir(L::SAVE_ROOT, false) else {
            return Vec::new();
        };
        let mut directories = entries
            .filter(|entry| entry.metadata.kind == EntryKind::Directory)
            .filter(|entry| {
                TitleId::from_directory(&entry.name).is_some_and(|title| title.depot == id)
            })
            .map(|entry| entry.path)
            .collect::<Vec<_>>();
        directories.sort();
        directories
    }

    fn launched_title(root: &VersionedStorage, id: SaveDepotId) -> Result<Option<String>, Error> {
        Ok(root
            .versioning()
            .attachment(id, AttachmentScope::History, SaveAttachmentKind::Title)?
            .and_then(|title| String::from_utf8(title).ok()))
    }

    fn read_sfo(root: &VersionedStorage, directory: &str) -> Option<Psf> {
        SonyMetadata::SFO_PATHS.iter().find_map(|suffix| {
            let path = format!("{directory}/{suffix}");
            SonyMetadata::read(root.open_read(&path).ok()?, &path).ok()
        })
    }
}

#[async_trait]
impl<L: SaveLayout> DirectorySaveLayout for SonySave<L> {
    const PLATFORM: &'static str = L::PLATFORM;
    const DEBUG_NAME: &'static str = L::DEBUG_NAME;

    async fn initialize(root: &VersionedStorage) -> Result<(), Error> {
        root.create_dir_all(L::SAVE_ROOT)?;
        L::initialize(root).await
    }

    fn claims(_root: &VersionedStorage, path: &str) -> bool {
        L::claims(path)
    }

    fn infer_save_depot(package: &Package) -> SaveDepotId {
        let raw = L::package_id(package)
            .expect("a Sony package must expose a product serial or title ID");
        let normalized = if raw.len() == 10 && raw.as_bytes()[4] == b'-' {
            format!("{}{}", &raw[..4], &raw[5..])
        } else {
            raw.to_owned()
        }
        .to_ascii_uppercase();
        TitleId::parse(&normalized)
            .expect("a Sony product code must contain exactly four letters and five digits")
            .depot
    }

    fn enumerate_saves(root: &VersionedStorage) -> Result<Vec<SaveDescriptor>, Error> {
        if !root.exists(L::SAVE_ROOT) {
            return Ok(Vec::new());
        }
        let entries = root.read_dir(L::SAVE_ROOT, false)?;
        let mut ids = entries
            .filter(|entry| entry.metadata.kind == EntryKind::Directory)
            .filter_map(|entry| TitleId::from_directory(&entry.name).map(|title| title.depot))
            .collect::<Vec<_>>();
        ids.sort_unstable();
        ids.dedup();
        Self::describe_saves(root, ids)
    }

    fn export_roots(root: &VersionedStorage, id: SaveDepotId) -> Result<Vec<String>, Error> {
        Ok(Self::canonical_directories(root, id))
    }

    fn describe_save(root: &VersionedStorage, id: SaveDepotId) -> Result<SaveDescriptor, Error> {
        let directories = Self::canonical_directories(root, id);
        if directories.is_empty() {
            return Err(Error::InvalidPath(format!(
                "Sony save family {:09x} is empty",
                id.0
            )));
        }
        let timestamp = DirectorySaveRepo::<Self>::latest_mtime(root, &directories);
        let sfo = directories
            .iter()
            .find_map(|directory| Self::read_sfo(root, directory));
        let title = match sfo
            .as_ref()
            .and_then(|sfo| sfo.get_string("TITLE"))
            .filter(|value| !value.is_empty())
        {
            Some(title) => title.to_owned(),
            None => Self::launched_title(root, id)?.unwrap_or_else(|| {
                directories[0]
                    .rsplit('/')
                    .next()
                    .unwrap_or("Sony save")
                    .to_owned()
            }),
        };
        let description = match sfo.as_ref().and_then(|sfo| {
            sfo.get_string(L::SUB_TITLE)
                .or_else(|| sfo.get_string(L::DETAIL))
        }) {
            Some(description) => description.to_owned(),
            None => directories
                .iter()
                .find_map(|directory| L::slot(root, directory))
                .map(|slot| slot.description)
                .unwrap_or_default(),
        };
        Ok(SaveDescriptor {
            id,
            title,
            description,
            timestamp,
            root_path: L::SAVE_ROOT.to_owned(),
        })
    }

    fn read_save_icon(root: &VersionedStorage, id: SaveDepotId) -> Result<Option<SaveIcon>, Error> {
        let paths = Self::canonical_directories(root, id)
            .into_iter()
            .flat_map(|directory| {
                SonyMetadata::ICON_PATHS
                    .map(|suffix| format!("{directory}/{suffix}"))
                    .into_iter()
                    .chain(L::slot(root, &directory).and_then(|slot| slot.icon))
            });
        for path in paths {
            if let Ok(bytes) = root.read_bytes(&path)
                && let Ok(icon) = SaveIcon::decode(&bytes)
            {
                return Ok(Some(icon));
            }
        }
        Ok(None)
    }

    async fn describe_launch(
        root: &VersionedStorage,
        package: &Package,
        path: &Path,
    ) -> Result<(), Error> {
        let Some(app) = L::app_root(path) else {
            return Ok(());
        };
        let title = SonyMetadata::SFO_PATHS
            .iter()
            .find_map(|suffix| {
                let path = app.join(suffix);
                let file = std::fs::File::open(&path).ok()?;
                SonyMetadata::read(file, &path.to_string_lossy()).ok()
            })
            .and_then(|sfo| SonyMetadata::title(&sfo).map(str::to_owned))
            .unwrap_or_default();
        let icon = SonyMetadata::ICON_PATHS
            .iter()
            .find_map(|suffix| SaveIcon::decode(&std::fs::read(app.join(suffix)).ok()?).ok())
            .map(|icon| icon.encode())
            .transpose()?
            .unwrap_or_default();
        root.versioning()
            .describe_history(
                Self::infer_save_depot(package),
                [
                    (SaveAttachmentKind::Icon, icon),
                    (SaveAttachmentKind::Title, title.into_bytes()),
                ],
            )
            .await
    }

    async fn install_save(
        root: &VersionedStorage,
        _: crate::history::SaveTransaction<'_>,
        blobs: SaveBlobStream<'_>,
    ) -> Result<SaveDepotId, Error> {
        let import = super::import::SaveImport::read(blobs, L::SAVE_ROOT).await?;
        for (target, blob) in import.files {
            root.install_file(Box::new(std::io::Cursor::new(blob.bytes)), &target)
                .await?;
        }
        Ok(import.title.depot)
    }

    fn prepare_watch(root: &VersionedStorage, _saves: &[SaveDepotId]) -> Result<(), Error> {
        root.create_dir_all(L::SAVE_ROOT)
    }
}
