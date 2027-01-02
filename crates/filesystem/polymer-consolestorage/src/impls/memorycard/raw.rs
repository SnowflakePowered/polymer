use std::fmt;

use crate::storage::MountableOverlay;
use crate::{BoxFuture, Error, InstallResult, MemoryStorage, MountableStorage, Reconcile};

pub(crate) struct MemoryCardStorage<C: super::MemoryCardCodec> {
    _backing: super::CanonicalMemoryCard<C>,
    storage: MemoryStorage,
    reconcile: Reconcile,
}

impl<C: super::MemoryCardCodec> MemoryCardStorage<C> {
    pub(crate) fn new(
        card: super::CanonicalMemoryCard<C>,
        primary: &[crate::savegame::SaveDepotId],
        bytes: Vec<u8>,
    ) -> Result<Self, Error> {
        let reconcile = C::reconcile(&card, primary)?;
        Ok(Self {
            _backing: card,
            storage: MemoryStorage::file(bytes, true),
            reconcile,
        })
    }
}

impl<C: super::MemoryCardCodec> crate::ReconciliableStorage for MemoryCardStorage<C> {
    fn reconcile(&self) -> Result<(), Error> {
        (self.reconcile)(&self.storage.read("")?)
    }

    fn filter(_path: &str) -> bool {
        true
    }
}

impl<C: super::MemoryCardCodec> fmt::Debug for MemoryCardStorage<C> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MemoryCardStorage")
            .finish_non_exhaustive()
    }
}

impl<C: super::MemoryCardCodec> MountableOverlay for MemoryCardStorage<C> {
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
