use super::storage::{StorageFileHandle, storage_error};
use crate::{
    AdoptHandle, FileKind, FileNode, MaterializationScope, Metadata, MetadataChanges, OpenFile,
    OpenOptions, ResourceFactory, Timestamps, VfsError, VfsResult,
};
use parking_lot::Mutex;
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
        Ok(Arc::new(MemoryFile {
            file: self.file.clone(),
            writable: self.writable,
        }))
    }
}

pub(super) struct MemoryFile {
    file: StorageMemoryFile,
    writable: bool,
}

impl MemoryFile {
    pub(super) fn new(file: StorageMemoryFile, writable: bool) -> Self {
        Self { file, writable }
    }
}

impl FileNode for MemoryFile {
    fn metadata(&self) -> VfsResult<Metadata> {
        let metadata = self.file.metadata();
        Ok(Metadata {
            kind: FileKind::File,
            len: metadata.len,
            readonly: !self.writable,
            sparse: false,
            timestamps: Timestamps::default(),
        })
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
        let adoption = Arc::new(MemoryFileAdoption {
            file: self.file.clone(),
            source,
            finalizing: Mutex::new(()),
        });
        adoption.finalize()?;
        Ok(adoption)
    }
}

struct MemoryFileAdoption {
    file: StorageMemoryFile,
    source: Arc<dyn FileNode>,
    finalizing: Mutex<()>,
}

impl AdoptHandle for MemoryFileAdoption {
    fn write(&self, offset: u64, buffer: &[u8]) -> VfsResult<()> {
        let _finalizing = self.finalizing.lock();
        self.file
            .handle(true)
            .write_all_at(offset, buffer)
            .map_err(|error| storage_error(error, ""))
    }

    fn truncate(&self, len: u64) -> VfsResult<()> {
        let _finalizing = self.finalizing.lock();
        self.file
            .handle(true)
            .set_len(len)
            .map_err(|error| storage_error(error, ""))
    }

    fn finalize(&self) -> VfsResult<()> {
        let _finalizing = self.finalizing.lock();
        let len = usize::try_from(self.source.metadata()?.len)
            .map_err(|_| VfsError::Unsupported("file length overflow".into()))?;
        let reader = self.source.open(OpenOptions {
            read: true,
            write: false,
            truncate: false,
        })?;
        let mut replacement = vec![0_u8; len];
        reader.copy_from_node(len as u64, |offset, bytes| {
            let offset = offset as usize;
            replacement[offset..offset + bytes.len()].copy_from_slice(bytes);
            Ok(())
        })?;
        // Only publish a fully read replacement. Every open handle shares the contents.
        self.file.replace_contents(replacement);
        Ok(())
    }
}
