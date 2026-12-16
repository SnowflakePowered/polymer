use super::storage::{AdoptSink, SourceAdoption, StorageFileHandle, storage_error};
use crate::{
    AdoptHandle, FileNode, MaterializationScope, Metadata, MetadataChanges, OpenFile, OpenOptions,
    ResourceFactory, VfsError, VfsResult,
};
use polymer_consolestorage::MemoryFile as StorageMemoryFile;
use std::sync::Arc;

pub struct MemoryFileFactory {
    file: StorageMemoryFile,
    writable: bool,
}

impl MemoryFileFactory {
    pub fn immutable(bytes: Vec<u8>) -> Self {
        Self {
            file: StorageMemoryFile::new(bytes),
            writable: false,
        }
    }

    pub fn writable(bytes: Vec<u8>) -> Self {
        Self {
            file: StorageMemoryFile::new(bytes),
            writable: true,
        }
    }
}

impl ResourceFactory<dyn FileNode> for MemoryFileFactory {
    fn materialize_in(&self, _scope: &mut MaterializationScope) -> VfsResult<Arc<dyn FileNode>> {
        Ok(Arc::new(MemoryFile::new(self.file.clone(), self.writable)))
    }
}

pub(crate) struct MemoryFile {
    file: StorageMemoryFile,
    writable: bool,
}

impl MemoryFile {
    pub(super) fn new(file: StorageMemoryFile, writable: bool) -> Self {
        Self { file, writable }
    }

    pub(crate) fn from_bytes(bytes: Vec<u8>, writable: bool) -> Self {
        Self::new(StorageMemoryFile::new(bytes), writable)
    }
}

impl FileNode for MemoryFile {
    fn metadata(&self) -> VfsResult<Metadata> {
        Ok(Metadata::file(self.file.metadata().len, !self.writable))
    }

    fn set_metadata(&self, changes: MetadataChanges) -> VfsResult<()> {
        VfsError::require_writable(self.writable)?;
        if let Some(len) = changes.len {
            self.file
                .handle(true)
                .set_len(len)
                .map_err(|error| storage_error(error, ""))?;
        }
        Ok(())
    }

    fn open(&self, options: OpenOptions) -> VfsResult<Box<dyn OpenFile>> {
        if options.write || options.truncate {
            VfsError::require_writable(self.writable)?;
        }
        if options.truncate {
            self.file
                .handle(true)
                .set_len(0)
                .map_err(|error| storage_error(error, ""))?;
        }
        let write_access = self.writable && options.write;
        Ok(Box::new(StorageFileHandle {
            handle: self.file.handle(write_access),
            path: String::new(),
            readonly: !self.writable,
            write_access,
        }))
    }

    fn adopt(&self, source: Arc<dyn FileNode>) -> VfsResult<Arc<dyn AdoptHandle>> {
        VfsError::require_writable(self.writable)?;
        SourceAdoption::start(MemoryAdoptSink(self.file.clone()), source)
    }
}

struct MemoryAdoptSink(StorageMemoryFile);

impl AdoptSink for MemoryAdoptSink {
    fn write(&self, offset: u64, buffer: &[u8]) -> VfsResult<()> {
        self.0
            .handle(true)
            .write_all_at(offset, buffer)
            .map_err(|error| storage_error(error, ""))
    }

    fn truncate(&self, len: u64) -> VfsResult<()> {
        self.0
            .handle(true)
            .set_len(len)
            .map_err(|error| storage_error(error, ""))
    }

    fn replace_from(&self, reader: &dyn OpenFile, len: u64) -> VfsResult<()> {
        let len = usize::try_from(len)
            .map_err(|_| VfsError::Unsupported("file length overflow".into()))?;
        let mut replacement = vec![0_u8; len];
        reader.copy_from_node(len as u64, |offset, bytes| {
            let offset = offset as usize;
            replacement[offset..offset + bytes.len()].copy_from_slice(bytes);
            Ok(())
        })?;
        self.0.replace_contents(replacement);
        Ok(())
    }
}
