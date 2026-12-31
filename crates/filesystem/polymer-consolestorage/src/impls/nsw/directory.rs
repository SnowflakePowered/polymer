use super::index::{Attribute, Index};
use crate::storage::MountableOverlay;
use crate::{Error, MountableStorage, StorageFile};
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Debug)]
pub(super) struct SwitchDirectories {
    storage: Arc<dyn MountableStorage>,
    pending: Mutex<BTreeMap<u64, Attribute>>,
}

impl SwitchDirectories {
    pub(super) fn mount(
        storage: Arc<dyn MountableStorage>,
        context: &crate::DirectoryPaths,
    ) -> Result<crate::DirectoryView, Error> {
        let program = context
            .get("titleId")
            .and_then(|id| super::SwitchLayout::title_id(id))
            .ok_or_else(|| Error::InvalidPath("titleId".into()))?;
        let uid = context
            .get("userId")
            .filter(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|id| u128::from_str_radix(id, 16).ok())
            .filter(|id| *id != 0)
            .ok_or_else(|| Error::InvalidPath("userId".into()))?;
        let mut index = Index::load(storage.as_ref())?;
        let mut pending = BTreeMap::new();
        let mut paths = BTreeMap::new();
        for (name, user) in [("account", Some(uid)), ("device", None)] {
            let key = Attribute::new(program, user);
            let id = index.allocate(storage.as_ref(), key)?;
            let base = format!("user/save/{id:016x}/");
            if !storage.exists(&format!("{base}ExtraData0")) {
                pending.insert(id, key);
            }
            paths.insert(name.to_owned(), format!("{base}0"));
        }
        Ok(crate::DirectoryView {
            storage: Arc::new(Self {
                storage,
                pending: Mutex::new(pending),
            }),
            paths,
        })
    }

    fn materialize(&self, path: &str) -> Result<(), Error> {
        let Some(name) = path
            .strip_prefix("user/save/")
            .and_then(|tail| tail.split('/').next())
        else {
            return Ok(());
        };
        let Ok(id) = u64::from_str_radix(name, 16) else {
            return Ok(());
        };
        let mut pending = self.pending.lock();
        let Some(&key) = pending.get(&id) else {
            return Ok(());
        };
        let base = format!("user/save/{id:016x}/");
        let extra = key.extra();
        for file in ["ExtraData0", "ExtraData1"] {
            let target = format!("{base}{file}");
            if !self.storage.exists(&target) {
                self.storage.create(&target)?.write_all_at(0, &extra)?;
            }
        }
        Index::load(self.storage.as_ref())?.publish(self.storage.as_ref())?;
        pending.remove(&id);
        Ok(())
    }
}

impl MountableOverlay for SwitchDirectories {
    fn inner(&self) -> &dyn MountableStorage {
        self.storage.as_ref()
    }

    fn create(&self, path: &str) -> Result<Arc<dyn StorageFile>, Error> {
        self.materialize(path)?;
        self.storage.create(path)
    }

    fn rename(&self, from: &str, to: &str) -> Result<(), Error> {
        self.materialize(to)?;
        self.storage.rename(from, to)
    }
}
