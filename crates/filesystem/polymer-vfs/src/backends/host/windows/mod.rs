mod nt;

pub(super) use nt::metadata_for;

use crate::{
    CreateOptions, DirectoryIterator, DirectoryNode, FileKind, FileNode, Metadata, MetadataChanges,
    Node, OpenFile, OpenOptions, RemoveKind, VfsComponent, VfsError, VfsPath, VfsPathBuf,
    VfsResult, Volume,
};
use nt::WinHandle;
use parking_lot::Mutex;
use std::{fs::File, path::Path, sync::Arc};
use windows::Wdk::Storage::FileSystem::{
    FILE_CREATE, FILE_DIRECTORY_FILE, FILE_NON_DIRECTORY_FILE, FILE_OPEN_IF,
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
    fn handle_kind(handle: &File) -> VfsResult<FileKind> {
        let metadata = handle.metadata()?;
        if metadata.is_dir() {
            Ok(FileKind::Directory)
        } else if metadata.is_file() {
            Ok(FileKind::File)
        } else {
            Err(VfsError::Unsupported(
                "host volume exposes only files and directories".into(),
            ))
        }
    }

    fn node(self: &Arc<Self>, handle: File) -> VfsResult<Node> {
        let kind = Self::handle_kind(&handle)?;
        let handle = Arc::new(handle);
        Ok(match kind {
            FileKind::Directory => Node::Directory(Arc::new(HostDirectory {
                volume: self.clone(),
                handle,
                enumeration: Mutex::new(()),
            })),
            FileKind::File => Node::File(Arc::new(HostFile {
                handle,
                writable: self.writable,
            })),
        })
    }

    fn open_child(self: &Arc<Self>, parent: &File, name: &VfsComponent) -> VfsResult<Option<Node>> {
        WinHandle(parent)
            .open_existing(name.as_slice(), self.writable)?
            .map(|handle| self.node(handle))
            .transpose()
    }

    fn resolve(self: &Arc<Self>, path: &VfsPath) -> VfsResult<CapturedNode> {
        let mut current = CapturedNode {
            handle: self.root.clone(),
            kind: FileKind::Directory,
        };
        for component in path.component_iter() {
            if current.kind != FileKind::Directory {
                return Err(VfsError::NotDirectory(VfsPathBuf::root()));
            }
            let handle = WinHandle(&current.handle)
                .open_existing(component.as_slice(), self.writable)?
                .ok_or_else(|| VfsError::NotFound(path.to_owned()))?;
            let kind = Self::handle_kind(&handle)?;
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
        let name = target
            .file_name_component()
            .ok_or_else(|| VfsError::Unsupported("the volume root has no name".into()))?;
        WinHandle(&source.handle).rename(&target_parent.handle, &name, replace_if_exists)
    }
}

impl DirectoryNode for HostDirectory {
    fn metadata(&self) -> VfsResult<Metadata> {
        Ok(Metadata::directory(!self.volume.writable))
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
        let handle = WinHandle(&self.handle).create_child(
            name.as_slice(),
            disposition,
            FILE_NON_DIRECTORY_FILE,
        )?;
        if !handle.metadata()?.is_file() {
            return Err(VfsError::IsDirectory(VfsPathBuf::root()));
        }
        Ok(Arc::new(HostFile {
            handle: Arc::new(handle),
            writable: self.volume.writable,
        }))
    }

    fn create_dir(&self, name: &VfsComponent) -> VfsResult<Arc<dyn DirectoryNode>> {
        VfsError::require_writable(self.volume.writable)?;
        let handle = WinHandle(&self.handle).create_child(
            name.as_slice(),
            FILE_CREATE,
            FILE_DIRECTORY_FILE,
        )?;
        if !handle.metadata()?.is_dir() {
            return Err(VfsError::NotDirectory(VfsPathBuf::root()));
        }
        Ok(Arc::new(HostDirectory {
            volume: self.volume.clone(),
            handle: Arc::new(handle),
            enumeration: Mutex::new(()),
        }))
    }

    fn remove(&self, name: &VfsComponent, kind: RemoveKind) -> VfsResult<()> {
        VfsError::require_writable(self.volume.writable)?;
        let handle = WinHandle(&self.handle)
            .open_existing(name.as_slice(), true)?
            .ok_or_else(|| VfsError::NotFound(VfsPathBuf::root()))?;
        let actual_kind = if handle.metadata()?.is_dir() {
            FileKind::Directory
        } else {
            FileKind::File
        };
        if actual_kind != kind {
            return match kind {
                FileKind::File => Err(VfsError::IsDirectory(VfsPathBuf::root())),
                FileKind::Directory => Err(VfsError::NotDirectory(VfsPathBuf::root())),
            };
        }
        WinHandle(&handle).delete()
    }
}
