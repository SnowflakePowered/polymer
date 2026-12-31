use super::{
    SwitchLayout, SwitchNand,
    index::{Attribute, Index},
};
use crate::savegame::{DirectorySaveLayout, Package, SaveDepotId, SaveDescriptor, SaveInstall};
use crate::{EntryKind, Error, MountableStorage, Storage, VersionedStorage};
use async_trait::async_trait;
use futures::StreamExt;
use std::collections::BTreeMap;

const ROOT: &str = "user/save";
const DIRECTORIES: [&str; 4] = [ROOT, "user/saveMeta", "system/save", "system/saveMeta"];
pub struct SwitchSaveLayout;

struct Owner {
    path: String,
}

impl Owner {
    fn parse(path: &str) -> Option<Self> {
        let mut parts = path.strip_prefix("user/save/")?.split('/');
        let name = parts.next()?;
        if name.len() != 16 || !name.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        if u64::from_str_radix(name, 16).ok()? == 0 {
            return None;
        }
        let path = format!("{ROOT}/{name}");
        if parts.any(|part| {
            part.is_empty()
                || part.ends_with(['.', ' '])
                || part.eq_ignore_ascii_case(".git")
                || part.contains(['\\', ':', '\0', '<', '>', '"', '|', '?', '*'])
        }) {
            return None;
        }
        Some(Self { path })
    }

    fn find(root: &VersionedStorage, id: SaveDepotId) -> Result<(String, Attribute), Error> {
        let (number, key) = Index::load(root)?.find(id)?.ok_or(Error::UnclaimedNand)?;
        Ok((format!("{ROOT}/{number:016x}"), key))
    }
}

impl SwitchSaveLayout {
    fn descriptor(
        root: &VersionedStorage,
        root_path: String,
        key: Attribute,
    ) -> Result<SaveDescriptor, Error> {
        let timestamp = root
            .read_dir(&root_path, true)?
            .filter(|e| e.metadata.kind == EntryKind::File)
            .map(|e| e.metadata.mtime)
            .max()
            .ok_or(Error::UnclaimedNand)?;
        Ok(SaveDescriptor {
            id: key.logical(),
            title: format!("{:016X}", key.program.get()),
            description: key.description(),
            root_path,
            timestamp,
        })
    }

    fn discard(root: &VersionedStorage, path: &str) -> Result<(), Error> {
        if !root.exists(path) {
            return Ok(());
        }
        let mut entries: Vec<_> = root.read_dir(path, true)?.map(|e| e.path).collect();
        entries.sort_unstable();
        for entry in entries.into_iter().rev() {
            root.remove(&entry)?;
        }
        root.remove(path)
    }

    fn publish(
        root: &VersionedStorage,
        expected: Option<SaveDepotId>,
        files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<SaveDepotId, Error> {
        let first = files.keys().next().ok_or(Error::UnclaimedNand)?;
        let owner = Owner::parse(first).ok_or_else(|| Error::InvalidPath(first.clone()))?;
        let mut key = None;
        for name in ["ExtraData0", "ExtraData1"] {
            if let Some(bytes) = files.get(&format!("{}/{name}", owner.path)) {
                let attr = Attribute::from_extra(bytes)
                    .ok_or_else(|| Error::InvalidPath(owner.path.clone()))?;
                if key.replace(attr).is_some_and(|value| value != attr) {
                    return Err(Error::HistoryConflict(
                        "inconsistent Switch save attributes".into(),
                    ));
                }
            }
        }
        let key = key.ok_or_else(|| Error::InvalidPath(owner.path.clone()))?;
        if expected.is_some_and(|id| id != key.logical()) {
            return Err(Error::HistoryConflict(
                "unexpected Switch save identity".into(),
            ));
        }
        let mut index = Index::load(root)?;
        let number = index.allocate(root, key)?;
        let destination = format!("{ROOT}/{number:016x}");
        Self::replace(root, &owner, &destination, files, &mut index)?;
        Ok(key.logical())
    }

    fn replace(
        root: &VersionedStorage,
        owner: &Owner,
        destination: &str,
        files: &BTreeMap<String, Vec<u8>>,
        index: &mut Index,
    ) -> Result<(), Error> {
        let stage = format!("import-{}", uuid::Uuid::new_v4());
        let backup = format!("{stage}-previous");
        let result = (|| {
            for (path, bytes) in files {
                if !path.starts_with(&format!("{}/", owner.path)) || Owner::parse(path).is_none() {
                    return Err(Error::InvalidPath(path.clone()));
                }
                root.install_bytes(bytes, &format!("{stage}{}", &path[owner.path.len()..]))?;
            }
            if !root.exists(&format!("{stage}/ExtraData0")) {
                let extra = root.read_bytes(&format!("{stage}/ExtraData1"))?;
                root.install_bytes(&extra, &format!("{stage}/ExtraData0"))?;
            }
            if root.exists(destination) {
                root.rename(destination, &backup)?;
            }
            if let Err(error) = root.rename(&stage, destination) {
                if root.exists(&backup) {
                    root.rename(&backup, destination)?;
                }
                return Err(error);
            }
            if let Err(error) = index.publish(root) {
                Self::discard(root, destination)?;
                if root.exists(&backup) {
                    root.rename(&backup, destination)?;
                }
                return Err(error);
            }
            Ok(())
        })();
        if result.is_err() {
            Self::discard(root, &stage)?;
        } else {
            Self::discard(root, &backup)?;
        }
        result
    }
}

#[async_trait]
impl DirectorySaveLayout for SwitchSaveLayout {
    fn directory_view(
        storage: std::sync::Arc<dyn crate::MountableStorage>,
        context: &crate::DirectoryPaths,
    ) -> Result<crate::DirectoryView, crate::Error> {
        super::directory::SwitchDirectories::mount(storage, context)
    }

    const PLATFORM: &'static str = SwitchNand::PLATFORM;
    const DEBUG_NAME: &'static str = "SwitchSaveRepo";

    async fn initialize(root: &VersionedStorage) -> Result<(), Error> {
        for path in DIRECTORIES {
            root.create_dir_all(path)?;
        }
        Ok(())
    }

    fn claims(_: &VersionedStorage, path: &str) -> bool {
        DIRECTORIES.contains(&path)
            || ["user/saveMeta/", "system/save/", "system/saveMeta/"]
                .iter()
                .any(|prefix| path.starts_with(prefix))
            || Owner::parse(path).is_some()
    }

    fn infer_save_depot(package: &Package) -> SaveDepotId {
        SwitchLayout::application(package).expect("Switch launch preflight requires a title ID")
    }

    fn enumerate_saves(root: &VersionedStorage) -> Result<Vec<SaveDescriptor>, Error> {
        let index = Index::load(root)?;
        let mut saves = BTreeMap::new();
        for (number, key) in index.users {
            let path = format!("{ROOT}/{number:016x}");
            if !root.exists(&path) {
                continue;
            }
            let id = key.logical();
            let descriptor = Self::descriptor(root, path, key)?;
            if saves.insert(id, descriptor).is_some() {
                return Err(Error::HistoryConflict(
                    "ambiguous Switch save identity".into(),
                ));
            }
        }
        Ok(saves.into_values().collect())
    }

    fn remove_save_files(
        root: &VersionedStorage,
        removal: &crate::savegame::SaveRemoval,
    ) -> Result<(), Error> {
        if removal.deleting {
            let mut index = Index::load(root)?;
            if let Some((number, _)) = index.find(removal.id)? {
                Self::discard(root, &format!("{ROOT}/{number:016x}"))?;
                index.remove(number);
                index.publish(root)?;
            }
        }
        Ok(())
    }

    fn export_roots(root: &VersionedStorage, id: SaveDepotId) -> Result<Vec<String>, Error> {
        Ok(vec![Owner::find(root, id)?.0])
    }

    fn describe_save(root: &VersionedStorage, id: SaveDepotId) -> Result<SaveDescriptor, Error> {
        let (root_path, key) = Owner::find(root, id)?;
        Self::descriptor(root, root_path, key)
    }

    async fn install_save(
        root: &VersionedStorage,
        mut install: SaveInstall<'_>,
    ) -> Result<SaveDepotId, Error> {
        let mut paths = std::collections::BTreeSet::new();
        let mut files = BTreeMap::new();
        while let Some(blob) = install.blobs.next().await {
            let path = blob
                .target_path
                .to_str()
                .ok_or(Error::UnclaimedNand)?
                .replace('\\', "/");
            if blake3::hash(&blob.bytes).as_bytes() != &blob.blake3 {
                return Err(Error::IntegrityMatchFailed { failed: path });
            }
            let key = path.to_ascii_lowercase();
            if !paths.insert(key.clone()) {
                return Err(Error::InvalidPath(key));
            }
            files.insert(path, blob.bytes);
        }
        for key in &paths {
            let mut ancestor = key.as_str();
            while let Some((parent, _)) = ancestor.rsplit_once('/') {
                if paths.contains(parent) {
                    return Err(Error::InvalidPath(parent.into()));
                }
                ancestor = parent;
            }
        }
        let _guard = if install.expected.is_none() {
            Some(root.versioning().try_profile_operation()?)
        } else {
            None
        };
        Self::publish(root, install.expected, &files)
    }
}
