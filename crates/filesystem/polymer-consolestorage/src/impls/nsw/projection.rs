use super::index::{Attribute, Index};
use crate::storage::MountableOverlay;
use crate::{Error, MountableStorage, StorageFile};
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Debug)]
pub(super) struct SwitchProjection {
    storage: Arc<dyn MountableStorage>,
    pending: Mutex<BTreeMap<u64, Attribute>>,
}

impl SwitchProjection {
    pub fn mount(storage: Arc<dyn MountableStorage>) -> Result<Arc<dyn MountableStorage>, Error> {
        Index::load(storage.as_ref())?.publish(storage.as_ref())?;
        Ok(Arc::new(Self {
            storage,
            pending: Mutex::default(),
        }))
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

impl MountableOverlay for SwitchProjection {
    fn inner(&self) -> &dyn MountableStorage {
        self.storage.as_ref()
    }

    fn resolve_directory(&self, path: &str) -> Result<String, Error> {
        let Some(key) = Attribute::parse(path)? else {
            return Ok(path.into());
        };
        let mut pending = self.pending.lock();
        let mut index = Index::load(self.storage.as_ref())?;
        index
            .users
            .extend(pending.iter().map(|(&number, &attr)| (number, attr)));
        let id = index.allocate(self.storage.as_ref(), key)?;
        let base = format!("user/save/{id:016x}/");
        if !self.storage.exists(&format!("{base}ExtraData0")) {
            pending.insert(id, key);
        }
        Ok(format!("{base}0"))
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
