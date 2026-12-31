use std::sync::Arc;

use parking_lot::Mutex;
use polymer_consolestorage::{EntryKind, Error as StorageError, MountableStorage, StorageFile};

use crate::{
    AdoptHandle, CreateOptions, DirectoryEntry, DirectoryIterator, DirectoryNode, FileKind,
    FileNode, FinalizationReason, Metadata, MetadataChanges, Node, OpenFile, OpenOptions,
    Permissions, RemoveKind, ResourceLease, VfsComponent, VfsError, VfsPath, VfsPathBuf, VfsResult,
    Volume,
};

pub(crate) type StoragePermissions = Arc<dyn Fn(&str) -> Permissions + Send + Sync>;

pub(crate) fn unrestricted() -> StoragePermissions {
    Arc::new(|_| Permissions::ALL)
}

#[derive(Clone)]
pub(super) struct StorageNode {
    storage: Arc<dyn MountableStorage>,
    path: String,
    permissions: StoragePermissions,
}

impl StorageNode {
    pub(super) fn new(
        storage: Arc<dyn MountableStorage>,
        path: String,
        permissions: StoragePermissions,
    ) -> Self {
        Self {
            storage,
            path,
            permissions,
        }
    }

    fn can_read(&self) -> bool {
        (self.permissions)(&self.path).can_read()
    }

    fn can_write(&self) -> bool {
        (self.permissions)(&self.path).can_write()
    }

    fn require_read(&self) -> VfsResult<()> {
        if self.can_read() {
            Ok(())
        } else {
            Err(VfsError::PermissionDenied(VfsPathBuf::storage(&self.path)))
        }
    }

    fn require_write(&self) -> VfsResult<()> {
        if self.can_write() {
            Ok(())
        } else {
            Err(VfsError::PermissionDenied(VfsPathBuf::storage(&self.path)))
        }
    }

    fn child(&self, name: &VfsComponent) -> Self {
        let name = name.to_string_lossy();
        let path = if self.path.is_empty() {
            name
        } else {
            format!("{}/{name}", self.path)
        };
        Self {
            storage: self.storage.clone(),
            path,
            permissions: self.permissions.clone(),
        }
    }

    fn rebase(&self, relative: &VfsPath) -> Self {
        let relative = relative.to_string_lossy();
        let relative = relative.trim_start_matches('/');
        let path = match (self.path.is_empty(), relative.is_empty()) {
            (true, _) => relative.to_owned(),
            (_, true) => self.path.clone(),
            _ => format!("{}/{relative}", self.path),
        };
        Self {
            storage: self.storage.clone(),
            path,
            permissions: self.permissions.clone(),
        }
    }

    fn error(&self, error: StorageError) -> VfsError {
        storage_error(error, &self.path)
    }

    fn metadata(&self, kind: FileKind) -> VfsResult<Metadata> {
        let metadata = self
            .storage
            .metadata(&self.path)
            .map_err(|error| self.error(error))?;
        let mut result = match kind {
            FileKind::File => Metadata::file(metadata.len, !self.can_write()),
            FileKind::Directory => Metadata::directory(!self.can_write()),
        };
        result.len = metadata.len;
        Ok(result)
    }

    fn into_node(self, kind: EntryKind) -> Node {
        match kind {
            EntryKind::Directory => Node::Directory(Arc::new(StorageDirectoryNode(self))),
            EntryKind::File => Node::File(Arc::new(StorageFileNode(self))),
        }
    }
}

pub(super) struct StorageVolume {
    root: StorageNode,
    pub(super) saves: Option<Arc<dyn polymer_consolestorage::SaveRepo>>,
}

impl StorageVolume {
    pub(super) fn new(
        storage: Arc<dyn MountableStorage>,
        root: String,
        permissions: StoragePermissions,
    ) -> Self {
        Self {
            root: StorageNode::new(storage, root, permissions),
            saves: None,
        }
    }
}

impl Volume for StorageVolume {
    fn mount(&self, codec: Option<crate::StorageCodec>) -> VfsResult<crate::StorageMount> {
        let Some(codec) = codec else {
            return Ok(crate::StorageMount::Node(Node::Directory(self.root()?)));
        };
        let crate::StorageCodec::Directories(codec) = codec else {
            return Err(VfsError::Unsupported(
                "expected a NAND directory codec".into(),
            ));
        };
        let Some(saves) = &self.saves else {
            return Ok(crate::StorageMount::Directories {
                volume: None,
                paths: codec.directories(Default::default())?,
            });
        };
        let view = saves.directory_view(self.root.storage.clone(), &codec.context)?;
        let volume = Self::new(
            view.storage,
            self.root.path.clone(),
            self.root.permissions.clone(),
        );
        Ok(crate::StorageMount::Directories {
            volume: Some(Arc::new(volume)),
            paths: codec.directories(view.paths)?,
        })
    }

    fn root(&self) -> VfsResult<Arc<dyn DirectoryNode>> {
        Ok(Arc::new(StorageDirectoryNode(self.root.clone())))
    }

    fn rename(&self, source: &VfsPath, target: &VfsPath) -> VfsResult<()> {
        let source = self.root.rebase(source);
        let target = self.root.rebase(target);
        source.require_write()?;
        target.require_write()?;
        self.root
            .storage
            .rename(&source.path, &target.path)
            .map_err(|error| source.error(error))
    }
}

struct StorageDirectoryNode(StorageNode);

impl DirectoryNode for StorageDirectoryNode {
    fn metadata(&self) -> VfsResult<Metadata> {
        self.0.metadata(FileKind::Directory)
    }

    fn set_metadata(&self, changes: MetadataChanges) -> VfsResult<()> {
        self.0.require_write()?;
        if changes.len.is_some() {
            return Err(VfsError::IsDirectory(VfsPathBuf::storage(&self.0.path)));
        }
        Ok(())
    }

    fn lookup(&self, name: &VfsComponent) -> VfsResult<Option<Node>> {
        let child = self.0.child(name);
        if !child.can_read() {
            return Ok(None);
        }
        match child.storage.metadata(&child.path) {
            Ok(metadata) => Ok(Some(child.into_node(metadata.kind))),
            Err(StorageError::Io { source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                Ok(None)
            }
            Err(error) => Err(child.error(error)),
        }
    }

    fn read_dir(&self) -> VfsResult<Box<DirectoryIterator>> {
        self.0.require_read()?;
        let listing = self
            .0
            .storage
            .read_dir(&self.0.path, false)
            .map_err(|error| self.0.error(error))?;
        let permissions = self.0.permissions.clone();
        let entries = listing
            .filter(|entry| permissions(&entry.path).can_read())
            .map(|entry| {
                let readonly = !permissions(&entry.path).can_write();
                VfsComponent::new(&entry.name).map(|name| DirectoryEntry {
                    name,
                    metadata: match entry.metadata.kind {
                        EntryKind::Directory => {
                            let mut meta = Metadata::directory(readonly);
                            meta.len = entry.metadata.len;
                            meta
                        }
                        EntryKind::File => Metadata::file(entry.metadata.len, readonly),
                    },
                })
            })
            .collect::<Vec<_>>();
        Ok(Box::new(entries.into_iter()))
    }

    fn create_file(
        &self,
        name: &VfsComponent,
        options: CreateOptions,
    ) -> VfsResult<Arc<dyn FileNode>> {
        let child = self.0.child(name);
        child.require_write()?;
        let exists = child.storage.exists(&child.path);
        if options.exclusive && exists {
            return Err(VfsError::AlreadyExists(VfsPathBuf::storage(&child.path)));
        }
        if !exists {
            child
                .storage
                .create(&child.path)
                .map_err(|error| child.error(error))?;
        }
        Ok(Arc::new(StorageFileNode(child)))
    }

    fn create_dir(&self, name: &VfsComponent) -> VfsResult<Arc<dyn DirectoryNode>> {
        let child = self.0.child(name);
        if child.storage.exists(&child.path) {
            return Err(VfsError::AlreadyExists(VfsPathBuf::storage(&child.path)));
        }
        child.require_write()?;
        child
            .storage
            .create_dir_all(&child.path)
            .map_err(|error| child.error(error))?;
        Ok(Arc::new(StorageDirectoryNode(child)))
    }

    fn remove(&self, name: &VfsComponent, kind: RemoveKind) -> VfsResult<()> {
        let child = self.0.child(name);
        child.require_write()?;
        let metadata = child
            .storage
            .metadata(&child.path)
            .map_err(|error| child.error(error))?;
        match (kind, metadata.kind) {
            (FileKind::File, EntryKind::Directory) => {
                Err(VfsError::IsDirectory(VfsPathBuf::storage(&child.path)))
            }
            (FileKind::Directory, EntryKind::File) => {
                Err(VfsError::NotDirectory(VfsPathBuf::storage(&child.path)))
            }
            _ => child
                .storage
                .remove(&child.path)
                .map_err(|error| child.error(error)),
        }
    }
}

pub(super) struct StorageFileNode(StorageNode);

impl StorageFileNode {
    pub(super) fn new(
        storage: Arc<dyn MountableStorage>,
        path: String,
        permissions: StoragePermissions,
    ) -> Self {
        Self(StorageNode::new(storage, path, permissions))
    }
}

impl FileNode for StorageFileNode {
    fn metadata(&self) -> VfsResult<Metadata> {
        self.0.metadata(FileKind::File)
    }

    fn set_metadata(&self, changes: MetadataChanges) -> VfsResult<()> {
        self.0.require_write()?;
        if let Some(len) = changes.len {
            self.0
                .storage
                .truncate(&self.0.path, len)
                .map_err(|error| self.0.error(error))?;
        }
        Ok(())
    }

    fn open(&self, options: OpenOptions) -> VfsResult<Box<dyn OpenFile>> {
        self.0.require_read()?;
        if options.write || options.truncate {
            self.0.require_write()?;
        }
        let handle = self
            .0
            .storage
            .open(&self.0.path, options.write)
            .map_err(|error| self.0.error(error))?;
        if options.truncate {
            self.0
                .storage
                .truncate(&self.0.path, 0)
                .map_err(|error| self.0.error(error))?;
        }
        let writable = self.0.can_write();
        Ok(Box::new(StorageFileHandle {
            handle,
            path: self.0.path.clone(),
            readonly: !writable,
            write_access: writable,
        }))
    }

    fn adopt(&self, source: Arc<dyn FileNode>) -> VfsResult<Arc<dyn AdoptHandle>> {
        let permissions = (self.0.permissions)(&self.0.path);
        if !permissions.contains(Permissions::WRITE | Permissions::ADOPT) {
            return Err(VfsError::Unsupported(
                "the storage file does not accept source-node adoption".into(),
            ));
        }
        SourceAdoption::start(StorageAdoptSink(self.0.clone()), source)
    }
}

pub(super) trait AdoptSink: Send + Sync + 'static {
    fn write(&self, offset: u64, buffer: &[u8]) -> VfsResult<()>;
    fn truncate(&self, len: u64) -> VfsResult<()>;
    fn replace_from(&self, reader: &dyn OpenFile, len: u64) -> VfsResult<()>;
}

pub(super) struct SourceAdoption<S> {
    sink: S,
    source: Arc<dyn FileNode>,
    finalizing: Mutex<()>,
}

impl<S: AdoptSink> SourceAdoption<S> {
    pub(super) fn start(sink: S, source: Arc<dyn FileNode>) -> VfsResult<Arc<dyn AdoptHandle>> {
        let adoption = Arc::new(Self {
            sink,
            source,
            finalizing: Mutex::new(()),
        });
        adoption.finalize()?;
        Ok(adoption)
    }
}

impl<S: AdoptSink> AdoptHandle for SourceAdoption<S> {
    fn write(&self, offset: u64, buffer: &[u8]) -> VfsResult<()> {
        let _finalizing = self.finalizing.lock();
        self.sink.write(offset, buffer)
    }

    fn truncate(&self, len: u64) -> VfsResult<()> {
        let _finalizing = self.finalizing.lock();
        self.sink.truncate(len)
    }

    fn finalize(&self) -> VfsResult<()> {
        let _finalizing = self.finalizing.lock();
        let len = self.source.metadata()?.len;
        let reader = self.source.open(OpenOptions::read_only())?;
        self.sink.replace_from(&*reader, len)
    }
}

struct StorageAdoptSink(StorageNode);

impl AdoptSink for StorageAdoptSink {
    fn write(&self, offset: u64, buffer: &[u8]) -> VfsResult<()> {
        let writer = self
            .0
            .storage
            .open(&self.0.path, true)
            .map_err(|error| self.0.error(error))?;
        writer
            .write_all_at(offset, buffer)
            .map_err(|error| self.0.error(error))
    }

    fn truncate(&self, len: u64) -> VfsResult<()> {
        self.0
            .storage
            .truncate(&self.0.path, len)
            .map_err(|error| self.0.error(error))
    }

    fn replace_from(&self, reader: &dyn OpenFile, len: u64) -> VfsResult<()> {
        self.truncate(len)?;
        let writer = self
            .0
            .storage
            .open(&self.0.path, true)
            .map_err(|error| self.0.error(error))?;
        reader.copy_from_node(len, |offset, bytes| {
            writer
                .write_all_at(offset, bytes)
                .map_err(|error| self.0.error(error))
        })?;
        writer.sync().map_err(|error| self.0.error(error))
    }
}

pub(super) struct StorageFileHandle {
    pub(super) handle: Arc<dyn StorageFile>,
    pub(super) path: String,
    pub(super) readonly: bool,
    pub(super) write_access: bool,
}

impl OpenFile for StorageFileHandle {
    fn metadata(&self) -> VfsResult<Metadata> {
        let metadata = self
            .handle
            .metadata()
            .map_err(|error| storage_error(error, &self.path))?;
        Ok(Metadata::file(metadata.len, self.readonly))
    }

    fn read(&self, offset: u64, buffer: &mut [u8]) -> VfsResult<usize> {
        self.handle
            .read_at(offset, buffer)
            .map_err(|error| storage_error(error, &self.path))
    }

    fn write(&self, offset: u64, buffer: &[u8]) -> VfsResult<usize> {
        if !self.write_access {
            return Err(VfsError::PermissionDenied(VfsPathBuf::storage(&self.path)));
        }
        self.handle
            .write_at(offset, buffer)
            .map_err(|error| storage_error(error, &self.path))
    }

    fn truncate(&self, len: u64) -> VfsResult<()> {
        if !self.write_access {
            return Err(VfsError::PermissionDenied(VfsPathBuf::storage(&self.path)));
        }
        self.handle
            .set_len(len)
            .map_err(|error| storage_error(error, &self.path))
    }

    fn flush(&self) -> VfsResult<()> {
        self.handle
            .flush()
            .map_err(|error| storage_error(error, &self.path))
    }

    fn sync(&self) -> VfsResult<()> {
        self.handle
            .sync()
            .map_err(|error| storage_error(error, &self.path))
    }
}

pub(super) struct StorageFinishFinalizer {
    pub(super) storage: Arc<dyn MountableStorage>,
    pub(super) entry: String,
    pub(super) after_failed_launch: bool,
}

impl ResourceLease for StorageFinishFinalizer {
    fn finalize(&self, reason: FinalizationReason) -> VfsResult<()> {
        if reason == FinalizationReason::LaunchFailed && !self.after_failed_launch {
            return Ok(());
        }
        Ok(self.storage.finish(&self.entry)?)
    }
}

pub(super) fn storage_error(error: StorageError, path: &str) -> VfsError {
    match VfsError::from(error) {
        VfsError::Io(source) => match source.kind() {
            std::io::ErrorKind::NotFound => VfsError::NotFound(VfsPathBuf::storage(path)),
            std::io::ErrorKind::PermissionDenied => {
                VfsError::PermissionDenied(VfsPathBuf::storage(path))
            }
            std::io::ErrorKind::AlreadyExists => VfsError::AlreadyExists(VfsPathBuf::storage(path)),
            std::io::ErrorKind::DirectoryNotEmpty => {
                VfsError::DirectoryNotEmpty(VfsPathBuf::storage(path))
            }
            _ => VfsError::Io(source),
        },
        other => other,
    }
}
