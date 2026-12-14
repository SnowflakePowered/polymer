use std::sync::Arc;

use dashmap::DashMap;
use polymer_consolestorage::MemoryFile as StorageMemoryFile;

use crate::{
    CreateOptions, DirectoryEntry, DirectoryIterator, DirectoryNode, FileKind, FileNode,
    MaterializationScope, Metadata, MetadataChanges, Node, OpenFile, OpenOptions, RemoveKind,
    ResourceFactory, Timestamps, VfsComponent, VfsError, VfsPath, VfsResult, Volume,
};

use super::memory::MemoryFile;

const REQUEST: &str = "request-";
const REPLY: &str = "reply-";

type Receiver = dyn Fn(u64, Vec<u8>) + Send + Sync;

/// A flat mailbox directory. Guest code writes `request-<id>` files; each one is delivered to the
/// receiver when its writer closes it, and the host answers by publishing `reply-<id>`.
#[derive(Clone)]
pub struct ChannelVolume(Arc<Inbox>);

impl std::fmt::Debug for ChannelVolume {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ChannelVolume")
            .finish_non_exhaustive()
    }
}

struct Inbox {
    receiver: Box<Receiver>,
    files: DashMap<String, StorageMemoryFile>,
}

impl ChannelVolume {
    pub fn new(receiver: impl Fn(u64, Vec<u8>) + Send + Sync + 'static) -> Self {
        Self(Arc::new(Inbox {
            receiver: Box::new(receiver),
            files: DashMap::new(),
        }))
    }

    pub fn reply(&self, id: u64, bytes: Vec<u8>) {
        self.0
            .files
            .insert(format!("{REPLY}{id}"), StorageMemoryFile::new(bytes));
    }
}

impl ResourceFactory<dyn Volume> for ChannelVolume {
    fn materialize_in(&self, _scope: &mut MaterializationScope) -> VfsResult<Arc<dyn Volume>> {
        Ok(Arc::new(self.clone()))
    }
}

impl Volume for ChannelVolume {
    fn root(&self) -> VfsResult<Arc<dyn DirectoryNode>> {
        Ok(Arc::new(Directory(self.0.clone())))
    }

    fn rename(&self, _source: &VfsPath, _target: &VfsPath) -> VfsResult<()> {
        Err(VfsError::Unsupported(
            "channel files cannot be renamed".to_owned(),
        ))
    }
}

struct Directory(Arc<Inbox>);

impl Directory {
    fn node(&self, name: &str, file: StorageMemoryFile) -> Arc<dyn FileNode> {
        Arc::new(InboxFile {
            inbox: self.0.clone(),
            name: name.to_owned(),
            file: MemoryFile::new(file, name.starts_with(REQUEST)),
        })
    }
}

impl Inbox {
    fn submit(&self, name: &str) {
        let Some(id) = name
            .strip_prefix(REQUEST)
            .and_then(|id| id.parse::<u64>().ok())
        else {
            return;
        };
        let Some(file) = self.files.get(name).map(|file| file.clone()) else {
            return;
        };
        let mut bytes = vec![0; file.metadata().len as usize];
        if file.handle(false).read_at(0, &mut bytes).is_ok() {
            (self.receiver)(id, bytes);
        }
    }
}

impl DirectoryNode for Directory {
    fn metadata(&self) -> VfsResult<Metadata> {
        Ok(Metadata {
            kind: FileKind::Directory,
            len: 0,
            readonly: false,
            sparse: false,
            timestamps: Timestamps::default(),
        })
    }

    fn set_metadata(&self, _changes: MetadataChanges) -> VfsResult<()> {
        Ok(())
    }

    fn lookup(&self, name: &VfsComponent) -> VfsResult<Option<Node>> {
        let name = name.to_string_lossy();
        let Some(file) = self.0.files.get(&name).map(|file| file.clone()) else {
            return Ok(None);
        };
        Ok(Some(Node::File(self.node(&name, file))))
    }

    fn read_dir(&self) -> VfsResult<Box<DirectoryIterator>> {
        let entries = self
            .0
            .files
            .iter()
            .map(|entry| {
                Ok(DirectoryEntry {
                    name: VfsComponent::new(entry.key())?,
                    metadata: Metadata {
                        kind: FileKind::File,
                        len: entry.value().metadata().len,
                        readonly: !entry.key().starts_with(REQUEST),
                        sparse: false,
                        timestamps: Timestamps::default(),
                    },
                })
            })
            .collect::<Vec<_>>();
        Ok(Box::new(entries.into_iter()))
    }

    fn create_file(
        &self,
        name: &VfsComponent,
        _options: CreateOptions,
    ) -> VfsResult<Arc<dyn FileNode>> {
        let name = name.to_string_lossy();
        if !name.starts_with(REQUEST) {
            return Err(VfsError::Unsupported(format!(
                "only {REQUEST}* files can be created here"
            )));
        }
        let file = StorageMemoryFile::new(Vec::new());
        self.0.files.insert(name.clone(), file.clone());
        Ok(self.node(&name, file))
    }

    fn create_dir(&self, _name: &VfsComponent) -> VfsResult<Arc<dyn DirectoryNode>> {
        Err(VfsError::Unsupported(
            "channel directories are flat".to_owned(),
        ))
    }

    fn remove(&self, name: &VfsComponent, _kind: RemoveKind) -> VfsResult<()> {
        self.0.files.remove(&name.to_string_lossy());
        Ok(())
    }
}

struct InboxFile {
    inbox: Arc<Inbox>,
    name: String,
    file: MemoryFile,
}

impl FileNode for InboxFile {
    fn metadata(&self) -> VfsResult<Metadata> {
        self.file.metadata()
    }

    fn set_metadata(&self, changes: MetadataChanges) -> VfsResult<()> {
        self.file.set_metadata(changes)
    }

    fn open(&self, options: OpenOptions) -> VfsResult<Box<dyn OpenFile>> {
        Ok(Box::new(InboxOpen {
            inner: self.file.open(options)?,
            submit: options
                .write
                .then(|| (self.inbox.clone(), self.name.clone())),
        }))
    }
}

struct InboxOpen {
    inner: Box<dyn OpenFile>,
    submit: Option<(Arc<Inbox>, String)>,
}

impl Drop for InboxOpen {
    fn drop(&mut self) {
        if let Some((inbox, name)) = self.submit.take() {
            inbox.submit(&name);
        }
    }
}

impl OpenFile for InboxOpen {
    fn metadata(&self) -> VfsResult<Metadata> {
        self.inner.metadata()
    }

    fn read(&self, offset: u64, buffer: &mut [u8]) -> VfsResult<usize> {
        self.inner.read(offset, buffer)
    }

    fn write(&self, offset: u64, buffer: &[u8]) -> VfsResult<usize> {
        self.inner.write(offset, buffer)
    }

    fn truncate(&self, len: u64) -> VfsResult<()> {
        self.inner.truncate(len)
    }

    fn flush(&self) -> VfsResult<()> {
        self.inner.flush()
    }

    fn sync(&self) -> VfsResult<()> {
        self.inner.sync()
    }
}
