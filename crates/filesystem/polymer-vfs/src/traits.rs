use crate::{VfsComponent, VfsError, VfsPath, VfsPathBuf, VfsResult};
use std::{fmt, sync::Arc};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileKind {
    File,
    Directory,
}

pub type RemoveKind = FileKind;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Timestamp {
    pub secs: i64,
    pub nanos: u32,
}

impl Timestamp {
    pub fn from_system_time(time: std::time::SystemTime) -> Self {
        match time.duration_since(std::time::UNIX_EPOCH) {
            Ok(duration) => Self {
                secs: duration.as_secs().min(i64::MAX as u64) as i64,
                nanos: duration.subsec_nanos(),
            },
            Err(error) => {
                let duration = error.duration();
                let secs = duration.as_secs().min(i64::MAX as u64) as i64;
                let nanos = duration.subsec_nanos();
                if nanos == 0 {
                    Self {
                        secs: -secs,
                        nanos: 0,
                    }
                } else {
                    Self {
                        secs: -secs - 1,
                        nanos: 1_000_000_000 - nanos,
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Timestamps {
    pub modified: Timestamp,
    pub changed: Timestamp,
    pub created: Timestamp,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Metadata {
    pub kind: FileKind,
    pub len: u64,
    pub readonly: bool,
    pub sparse: bool,
    pub timestamps: Timestamps,
}

impl Metadata {
    pub const fn file(len: u64, readonly: bool) -> Self {
        Self {
            kind: FileKind::File,
            len,
            readonly,
            sparse: false,
            timestamps: Timestamps {
                modified: Timestamp { secs: 0, nanos: 0 },
                changed: Timestamp { secs: 0, nanos: 0 },
                created: Timestamp { secs: 0, nanos: 0 },
            },
        }
    }

    pub const fn directory(readonly: bool) -> Self {
        Self {
            kind: FileKind::Directory,
            len: 0,
            readonly,
            sparse: false,
            timestamps: Timestamps {
                modified: Timestamp { secs: 0, nanos: 0 },
                changed: Timestamp { secs: 0, nanos: 0 },
                created: Timestamp { secs: 0, nanos: 0 },
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MetadataChanges {
    pub len: Option<u64>,
    pub readonly: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct OpenOptions {
    pub read: bool,
    pub write: bool,
    pub truncate: bool,
}

impl OpenOptions {
    pub const fn read_only() -> Self {
        Self {
            read: true,
            write: false,
            truncate: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CreateOptions {
    pub exclusive: bool,
}

#[derive(Clone)]
pub enum Node {
    File(Arc<dyn FileNode>),
    Directory(Arc<dyn DirectoryNode>),
    SyntheticDirectory,
}

impl Node {
    pub const fn kind(&self) -> FileKind {
        match self {
            Self::File(_) => FileKind::File,
            Self::Directory(_) | Self::SyntheticDirectory => FileKind::Directory,
        }
    }

    pub fn metadata(&self) -> VfsResult<Metadata> {
        match self {
            Self::File(file) => file.metadata(),
            Self::Directory(directory) => directory.metadata(),
            Self::SyntheticDirectory => Ok(Metadata::directory(true)),
        }
    }
}

impl fmt::Debug for Node {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("Node").field(&self.kind()).finish()
    }
}

#[derive(Clone, Debug)]
pub struct DirectoryEntry {
    pub name: VfsComponent,
    pub metadata: Metadata,
}

impl DirectoryEntry {
    pub const fn kind(&self) -> FileKind {
        self.metadata.kind
    }
}

pub type DirectoryIterator = dyn Iterator<Item = VfsResult<DirectoryEntry>> + Send;

pub trait OpenFile: Send + Sync {
    fn metadata(&self) -> VfsResult<Metadata>;
    fn read(&self, offset: u64, buffer: &mut [u8]) -> VfsResult<usize>;

    fn write(&self, _offset: u64, _buffer: &[u8]) -> VfsResult<usize> {
        Err(VfsError::PermissionDenied(VfsPathBuf::root()))
    }

    fn truncate(&self, _len: u64) -> VfsResult<()> {
        Err(VfsError::PermissionDenied(VfsPathBuf::root()))
    }

    fn flush(&self) -> VfsResult<()>;
    fn sync(&self) -> VfsResult<()>;

    fn set_sparse(&self) -> VfsResult<()> {
        Err(VfsError::Unsupported(
            "the file does not support sparse allocation".into(),
        ))
    }

    #[cfg(unix)]
    fn host_file(&self, _writable: bool) -> Option<&std::fs::File> {
        None
    }
}

impl dyn OpenFile + '_ {
    pub(crate) fn copy_from_node(
        &self,
        len: u64,
        mut write: impl FnMut(u64, &[u8]) -> VfsResult<()>,
    ) -> VfsResult<()> {
        let mut offset = 0_u64;
        let mut buffer = vec![0_u8; 64 * 1024];
        while offset < len {
            let remaining = usize::try_from((len - offset).min(buffer.len() as u64))
                .expect("bounded by the transfer buffer");
            let read = self.read(offset, &mut buffer[..remaining])?;
            if read == 0 {
                return Err(VfsError::Io(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "adopted source became shorter while reconciling",
                )));
            }
            write(offset, &buffer[..read])?;
            offset += read as u64;
        }
        Ok(())
    }
}

pub trait AdoptHandle: Send + Sync {
    fn write(&self, offset: u64, buffer: &[u8]) -> VfsResult<()>;
    fn truncate(&self, len: u64) -> VfsResult<()>;
    fn finalize(&self) -> VfsResult<()>;
}

pub trait FileNode: Send + Sync {
    fn metadata(&self) -> VfsResult<Metadata>;

    fn set_metadata(&self, _changes: MetadataChanges) -> VfsResult<()> {
        Err(VfsError::PermissionDenied(VfsPathBuf::root()))
    }

    fn open(&self, options: OpenOptions) -> VfsResult<Box<dyn OpenFile>>;

    fn adopt(&self, _source: Arc<dyn FileNode>) -> VfsResult<Arc<dyn AdoptHandle>> {
        Err(VfsError::Unsupported(
            "the target file does not accept source-node adoption".into(),
        ))
    }
}

pub trait DirectoryNode: Send + Sync {
    fn metadata(&self) -> VfsResult<Metadata>;

    fn set_metadata(&self, _changes: MetadataChanges) -> VfsResult<()> {
        Err(VfsError::PermissionDenied(VfsPathBuf::root()))
    }

    fn lookup(&self, name: &VfsComponent) -> VfsResult<Option<Node>>;
    fn read_dir(&self) -> VfsResult<Box<DirectoryIterator>>;

    fn create_file(
        &self,
        _name: &VfsComponent,
        _options: CreateOptions,
    ) -> VfsResult<Arc<dyn FileNode>> {
        Err(VfsError::PermissionDenied(VfsPathBuf::root()))
    }

    fn create_dir(&self, _name: &VfsComponent) -> VfsResult<Arc<dyn DirectoryNode>> {
        Err(VfsError::PermissionDenied(VfsPathBuf::root()))
    }

    fn remove(&self, _name: &VfsComponent, _kind: RemoveKind) -> VfsResult<()> {
        Err(VfsError::PermissionDenied(VfsPathBuf::root()))
    }
}

pub enum StorageMount {
    Node(Node),
    Directories {
        volume: Option<Arc<dyn Volume>>,
        paths: std::collections::BTreeMap<String, String>,
    },
}

pub trait Volume: Send + Sync {
    fn root(&self) -> VfsResult<Arc<dyn DirectoryNode>>;

    fn mount(&self, codec: Option<crate::StorageCodec>) -> VfsResult<StorageMount> {
        match codec {
            None => Ok(StorageMount::Node(Node::Directory(self.root()?))),
            Some(crate::StorageCodec::Directories(codec)) => Ok(StorageMount::Directories {
                volume: None,
                paths: codec.directories(Default::default())?,
            }),
            Some(codec) => Err(VfsError::Unsupported(format!(
                "this storage does not support the '{}' codec",
                codec.name()
            ))),
        }
    }

    fn rename(&self, _source: &VfsPath, _target: &VfsPath) -> VfsResult<()> {
        Err(VfsError::PermissionDenied(VfsPathBuf::root()))
    }

    fn replace(&self, source: &VfsPath, target: &VfsPath) -> VfsResult<()> {
        self.rename(source, target)
    }

    fn detach(&self, _source: &VfsPath) -> VfsResult<()> {
        Err(VfsError::Unsupported(
            "the source volume cannot detach file nodes".into(),
        ))
    }

    #[cfg(unix)]
    fn symlink_target(&self) -> Option<&std::path::Path> {
        None
    }
}
