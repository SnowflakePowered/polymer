use std::fmt;

use crate::storage::MountableOverlay;
use crate::{
    BoxFuture, Error, InstallResult, MemoryCard, MemoryStorage, MountableStorage, Reconcile,
};

pub(crate) struct MemoryCardStorage<T: MemoryCard + 'static> {
    _backing: T,
    storage: MemoryStorage,
    reconcile: Reconcile,
}

impl<T: MemoryCard + 'static> MemoryCardStorage<T> {
    pub(crate) fn new(
        card: T,
        primary: &[crate::savegame::SaveDepotId],
        bytes: Vec<u8>,
    ) -> Result<Self, Error> {
        let reconcile = card.reconcile(primary)?;
        Ok(Self {
            _backing: card,
            storage: MemoryStorage::file(bytes, true),
            reconcile,
        })
    }
}

impl<T: MemoryCard + 'static> crate::ReconciliableStorage for MemoryCardStorage<T> {
    fn reconcile(&self) -> Result<(), Error> {
        (self.reconcile)(&self.storage.read("")?)
    }

    fn filter(_path: &str) -> bool {
        true
    }
}

impl<T: MemoryCard + 'static> fmt::Debug for MemoryCardStorage<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MemoryCardStorage")
            .finish_non_exhaustive()
    }
}

impl<T: MemoryCard + 'static> MountableOverlay for MemoryCardStorage<T> {
    fn inner(&self) -> &dyn MountableStorage {
        &self.storage
    }

    fn create_dir_all(&self, _path: &str) -> Result<(), Error> {
        Err(Error::Unsupported(
            "a raw memory-card view is a file".to_owned(),
        ))
    }

    fn install_file<'a>(
        &'a self,
        _source: Box<dyn tokio::io::AsyncRead + Send + Unpin>,
        _dest: &str,
    ) -> BoxFuture<'a, Result<InstallResult, Error>> {
        Box::pin(async {
            Err(Error::Unsupported(
                "files cannot be installed inside a raw memory-card view".to_owned(),
            ))
        })
    }

    fn rename(&self, _from: &str, _to: &str) -> Result<(), Error> {
        Err(Error::Unsupported(
            "a raw memory-card view has one fixed entry".to_owned(),
        ))
    }
}
