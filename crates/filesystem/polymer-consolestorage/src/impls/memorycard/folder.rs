use std::fmt;
use std::sync::Arc;

use crate::storage::MountableOverlay;
use crate::{
    Error, FolderBuild, FolderCodec, FolderFiles, FolderSplit, MemoryStorage, MountableStorage,
    ReconciliableStorage,
};

type Split = Box<dyn Fn(FolderSplit) -> Result<(), Error> + Send + Sync>;

/// An in-memory folder built and split by a plugin codec.
pub(crate) struct FolderCodecStorage {
    storage: MemoryStorage,
    codec: Arc<dyn FolderCodec>,
    context: FolderFiles,
    split: Split,
}

impl FolderCodecStorage {
    pub(crate) fn new(
        codec: Arc<dyn FolderCodec>,
        input: FolderBuild,
        split: impl Fn(FolderSplit) -> Result<(), Error> + Send + Sync + 'static,
    ) -> Result<Self, Error> {
        let context = input.context.clone();
        let mut expected = input.saves.clone();
        let files = codec.build(input)?;
        let mut decoded = codec
            .split(files.clone(), context.clone())?
            .map(|split| split.entries)
            .unwrap_or_default();
        expected.sort_by(|left, right| left.name().cmp(right.name()));
        decoded.sort_by(|left, right| left.name.cmp(&right.name));
        if expected.len() != decoded.len()
            || !expected
                .iter()
                .zip(&decoded)
                .all(|(save, entry)| save.reads_back(entry))
        {
            return Err(Error::Unsupported(
                "the codec does not read back the saves it built".to_owned(),
            ));
        }
        let storage = MemoryStorage::writable(
            files
                .into_iter()
                .map(|(path, bytes)| (path, bytes.into_vec())),
        )?;
        Ok(Self {
            storage,
            codec,
            context,
            split: Box::new(split),
        })
    }

    pub(crate) fn file_names(&self) -> Vec<String> {
        self.storage.snapshot_files().into_keys().collect()
    }
}

impl ReconciliableStorage for FolderCodecStorage {
    fn reconcile(&self) -> Result<(), Error> {
        let files = self
            .storage
            .snapshot_files()
            .into_iter()
            .map(|(path, bytes)| (path, bytes.into()))
            .collect();
        match self.codec.split(files, self.context.clone()) {
            Ok(Some(split)) => (self.split)(split),
            Ok(None) | Err(_) => Ok(()),
        }
    }

    fn filter(_path: &str) -> bool {
        true
    }
}

impl MountableOverlay for FolderCodecStorage {
    fn inner(&self) -> &dyn MountableStorage {
        &self.storage
    }

    fn rename(&self, from: &str, to: &str) -> Result<(), Error> {
        if to
            .rsplit('/')
            .next()
            .is_some_and(|name| self.codec.discards(name))
        {
            return self.storage.remove_tree(from);
        }
        self.storage.rename(from, to)
    }
}

impl fmt::Debug for FolderCodecStorage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FolderCodecStorage")
            .field("storage", &self.storage)
            .finish_non_exhaustive()
    }
}
