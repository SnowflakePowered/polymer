mod nt;

pub(super) use nt::metadata_for;

use crate::{
    CreateOptions, DirectoryIterator, DirectoryNode, FileKind, FileNode, Metadata, MetadataChanges,
    Node, OpenFile, OpenOptions, RemoveKind, Timestamps, VfsComponent, VfsError, VfsPath,
    VfsPathBuf, VfsResult, Volume,
};
use nt::WinHandle;
use parking_lot::Mutex;
use std::{fs::File, path::Path, sync::Arc};
use windows::Wdk::Storage::FileSystem::{
    FILE_CREATE, FILE_DIRECTORY_FILE, FILE_NON_DIRECTORY_FILE, FILE_OPEN,
    FILE_OPEN_FOR_BACKUP_INTENT, FILE_OPEN_IF, FILE_OPEN_REPARSE_POINT,
    FILE_SYNCHRONOUS_IO_NONALERT,
};
use windows::Win32::Foundation::{
    STATUS_OBJECT_NAME_COLLISION, STATUS_OBJECT_NAME_NOT_FOUND, STATUS_OBJECT_PATH_NOT_FOUND,
};

pub(super) struct HostFile {
    handle: Arc<File>,
    writable: bool,
}

impl HostFile {
    pub(super) fn new(path: &Path, writable: bool) -> VfsResult<Self> {
        let handle = WinHandle::open_root(path, writable, false)?;
        WinHandle(&handle).require_regular_file()?;
        Ok(Self {
            handle: Arc::new(handle),
            writable,
        })
    }
}

impl FileNode for HostFile {
    fn metadata(&self) -> VfsResult<Metadata> {
        metadata_for(&self.handle, self.writable)
    }

    fn set_metadata(&self, changes: MetadataChanges) -> VfsResult<()> {
        WinHandle(&self.handle).set_metadata(self.writable, changes, false)
    }

    fn open(&self, options: OpenOptions) -> VfsResult<Box<dyn OpenFile>> {
        WinHandle(&self.handle).reopen(self.writable, options)
    }
}

pub(super) struct HostVolume {
    inner: Arc<HostVolumeInner>,
}

struct HostVolumeInner {
    root: Arc<File>,
    writable: bool,
}

struct HostDirectory {
    volume: Arc<HostVolumeInner>,
    handle: Arc<File>,
    enumeration: Mutex<()>,
}

struct HostTreeFile {
    volume: Arc<HostVolumeInner>,
    handle: Arc<File>,
}

struct CapturedNode {
    handle: Arc<File>,
    kind: FileKind,
}

impl HostVolume {
    pub(super) fn new(root: &Path, writable: bool, _internal_links: bool) -> VfsResult<Self> {
        let root = WinHandle::open_root(root, writable, true)?;
        WinHandle(&root).require_directory()?;
        Ok(Self {
            inner: Arc::new(HostVolumeInner {
                root: Arc::new(root),
                writable,
            }),
        })
    }
}

impl HostVolumeInner {
    fn node(self: &Arc<Self>, handle: File) -> VfsResult<Node> {
        WinHandle(&handle).reject_reparse_point()?;
        let metadata = handle.metadata()?;
        let handle = Arc::new(handle);
        if metadata.is_dir() {
            Ok(Node::Directory(Arc::new(HostDirectory {
                volume: self.clone(),
                handle,
                enumeration: Mutex::new(()),
            })))
        } else if metadata.is_file() {
            Ok(Node::File(Arc::new(HostTreeFile {
                volume: self.clone(),
                handle,
            })))
        } else {
            Err(VfsError::Unsupported(
                "host volume exposes only files and directories".into(),
            ))
        }
    }

    fn open_child(self: &Arc<Self>, parent: &File, name: &VfsComponent) -> VfsResult<Option<Node>> {
        match WinHandle(parent).open_relative(
            name.as_slice(),
            WinHandle::desired_access(self.writable),
            FILE_OPEN,
            FILE_OPEN_FOR_BACKUP_INTENT | FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT,
        ) {
            Ok(handle) => self.node(handle).map(Some),
            Err(status)
                if status == STATUS_OBJECT_NAME_NOT_FOUND
                    || status == STATUS_OBJECT_PATH_NOT_FOUND =>
            {
                Ok(None)
            }
            Err(status) => Err(WinHandle::nt_error(status)),
        }
    }

    fn resolve(self: &Arc<Self>, path: &VfsPath) -> VfsResult<CapturedNode> {
        let mut current = CapturedNode {
            handle: self.root.clone(),
            kind: FileKind::Directory,
        };
        for component in path.components() {
            if current.kind != FileKind::Directory {
                return Err(VfsError::NotDirectory(VfsPathBuf::root()));
            }
            let name: VfsComponent =
                VfsComponent::from_units(crate::PathStr::as_slice(component).to_vec())?;
            let handle = match WinHandle(&current.handle).open_relative(
                name.as_slice(),
                WinHandle::desired_access(self.writable),
                FILE_OPEN,
                FILE_OPEN_FOR_BACKUP_INTENT
                    | FILE_OPEN_REPARSE_POINT
                    | FILE_SYNCHRONOUS_IO_NONALERT,
            ) {
                Ok(handle) => handle,
                Err(status)
                    if status == STATUS_OBJECT_NAME_NOT_FOUND
                        || status == STATUS_OBJECT_PATH_NOT_FOUND =>
                {
                    return Err(VfsError::NotFound(path.to_owned()));
                }
                Err(status) => return Err(WinHandle::nt_error(status)),
            };
            WinHandle(&handle).reject_reparse_point()?;
            let metadata = handle.metadata()?;
            let kind = if metadata.is_dir() {
                FileKind::Directory
            } else if metadata.is_file() {
                FileKind::File
            } else {
                return Err(VfsError::Unsupported(
                    "host volume exposes only files and directories".into(),
                ));
            };
            current = CapturedNode {
                handle: Arc::new(handle),
                kind,
            };
        }
        Ok(current)
    }
}

impl Volume for HostVolume {
    fn root(&self) -> VfsResult<Arc<dyn DirectoryNode>> {
        Ok(Arc::new(HostDirectory {
            volume: self.inner.clone(),
            handle: self.inner.root.clone(),
            enumeration: Mutex::new(()),
        }))
    }

    fn rename(&self, source: &VfsPath, target: &VfsPath) -> VfsResult<()> {
        self.rename_inner(source, target, false)
    }

    fn replace(&self, source: &VfsPath, target: &VfsPath) -> VfsResult<()> {
        self.rename_inner(source, target, true)
    }

    fn detach(&self, source: &VfsPath) -> VfsResult<()> {
        VfsError::require_writable(self.inner.writable)?;
        let source = self.inner.resolve(source)?;
        if source.kind != FileKind::File {
            return Err(VfsError::IsDirectory(VfsPathBuf::root()));
        }
        WinHandle(&source.handle).detach()
    }
}

impl HostVolume {
    fn rename_inner(
        &self,
        source: &VfsPath,
        target: &VfsPath,
        replace_if_exists: bool,
    ) -> VfsResult<()> {
        VfsError::require_writable(self.inner.writable)?;
        let source = self.inner.resolve(source)?;
        let target_parent = target
            .parent()
            .ok_or_else(|| VfsError::Unsupported("the volume root cannot be replaced".into()))?;
        let target_parent = self.inner.resolve(target_parent.as_path())?;
        if target_parent.kind != FileKind::Directory {
            return Err(VfsError::NotDirectory(VfsPathBuf::root()));
        }
        WinHandle(&source.handle).rename(
            &target_parent.handle,
            &target
                .file_name_component()?
                .ok_or_else(|| VfsError::Unsupported("the volume root has no name".into()))?,
            replace_if_exists,
        )
    }
}

impl DirectoryNode for HostDirectory {
    fn metadata(&self) -> VfsResult<Metadata> {
        Ok(Metadata {
            kind: FileKind::Directory,
            len: 0,
            readonly: !self.volume.writable,
            sparse: false,
            timestamps: Timestamps::default(),
        })
    }

    fn set_metadata(&self, changes: MetadataChanges) -> VfsResult<()> {
        WinHandle(&self.handle).set_metadata(self.volume.writable, changes, true)
    }

    fn lookup(&self, name: &VfsComponent) -> VfsResult<Option<Node>> {
        self.volume.open_child(&self.handle, name)
    }

    fn read_dir(&self) -> VfsResult<Box<DirectoryIterator>> {
        let _enumeration = self.enumeration.lock();
        let entries = WinHandle(&self.handle)
            .directory_entries(self.volume.writable)?
            .into_iter()
            .map(Ok)
            .collect::<Vec<_>>();
        Ok(Box::new(entries.into_iter()))
    }

    fn create_file(
        &self,
        name: &VfsComponent,
        options: CreateOptions,
    ) -> VfsResult<Arc<dyn FileNode>> {
        VfsError::require_writable(self.volume.writable)?;
        let disposition = if options.exclusive {
            FILE_CREATE
        } else {
            FILE_OPEN_IF
        };
        let handle = match WinHandle(&self.handle).open_relative(
            name.as_slice(),
            WinHandle::desired_access(true),
            disposition,
            FILE_NON_DIRECTORY_FILE
                | FILE_OPEN_FOR_BACKUP_INTENT
                | FILE_OPEN_REPARSE_POINT
                | FILE_SYNCHRONOUS_IO_NONALERT,
        ) {
            Ok(handle) => handle,
            Err(status) if status == STATUS_OBJECT_NAME_COLLISION => {
                return Err(VfsError::AlreadyExists(VfsPathBuf::root()));
            }
            Err(status) => return Err(WinHandle::nt_error(status)),
        };
        WinHandle(&handle).reject_reparse_point()?;
        WinHandle(&handle).require_regular_file()?;
        Ok(Arc::new(HostTreeFile {
            volume: self.volume.clone(),
            handle: Arc::new(handle),
        }))
    }

    fn create_dir(&self, name: &VfsComponent) -> VfsResult<Arc<dyn DirectoryNode>> {
        VfsError::require_writable(self.volume.writable)?;
        let handle = match WinHandle(&self.handle).open_relative(
            name.as_slice(),
            WinHandle::desired_access(true),
            FILE_CREATE,
            FILE_DIRECTORY_FILE
                | FILE_OPEN_FOR_BACKUP_INTENT
                | FILE_OPEN_REPARSE_POINT
                | FILE_SYNCHRONOUS_IO_NONALERT,
        ) {
            Ok(handle) => handle,
            Err(status) if status == STATUS_OBJECT_NAME_COLLISION => {
                return Err(VfsError::AlreadyExists(VfsPathBuf::root()));
            }
            Err(status) => return Err(WinHandle::nt_error(status)),
        };
        WinHandle(&handle).reject_reparse_point()?;
        WinHandle(&handle).require_directory()?;
        Ok(Arc::new(HostDirectory {
            volume: self.volume.clone(),
            handle: Arc::new(handle),
            enumeration: Mutex::new(()),
        }))
    }

    fn remove(&self, name: &VfsComponent, kind: RemoveKind) -> VfsResult<()> {
        VfsError::require_writable(self.volume.writable)?;
        let handle = match WinHandle(&self.handle).open_relative(
            name.as_slice(),
            WinHandle::desired_access(true),
            FILE_OPEN,
            FILE_OPEN_FOR_BACKUP_INTENT | FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT,
        ) {
            Ok(handle) => handle,
            Err(status)
                if status == STATUS_OBJECT_NAME_NOT_FOUND
                    || status == STATUS_OBJECT_PATH_NOT_FOUND =>
            {
                return Err(VfsError::NotFound(VfsPathBuf::root()));
            }
            Err(status) => return Err(WinHandle::nt_error(status)),
        };
        WinHandle(&handle).reject_reparse_point()?;
        let metadata = handle.metadata()?;
        let actual_kind = if metadata.is_dir() {
            FileKind::Directory
        } else {
            FileKind::File
        };
        if actual_kind
            != match kind {
                RemoveKind::File => FileKind::File,
                RemoveKind::Directory => FileKind::Directory,
            }
        {
            return match kind {
                RemoveKind::File => Err(VfsError::IsDirectory(VfsPathBuf::root())),
                RemoveKind::Directory => Err(VfsError::NotDirectory(VfsPathBuf::root())),
            };
        }
        WinHandle(&handle).delete()
    }
}

impl FileNode for HostTreeFile {
    fn metadata(&self) -> VfsResult<Metadata> {
        metadata_for(&self.handle, self.volume.writable)
    }

    fn set_metadata(&self, changes: MetadataChanges) -> VfsResult<()> {
        WinHandle(&self.handle).set_metadata(self.volume.writable, changes, false)
    }

    fn open(&self, options: OpenOptions) -> VfsResult<Box<dyn OpenFile>> {
        WinHandle(&self.handle).reopen(self.volume.writable, options)
    }
}
