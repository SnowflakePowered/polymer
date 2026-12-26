use crate::wire::{
    Attributes, Change, Entry, Frame, ItemKind, MAX_IO, REPLY_DATA, Request, Response, WireTime,
};
use dashmap::DashMap;
use polymer_vfs::{
    CreateOptions, FileKind, Metadata, MetadataChanges, OpenFile, OpenOptions, PreparedFilesystem,
    RemoveKind, ResourceOrigin, Timestamp, VfsError, VfsPathBuf, VfsResult,
};
use std::{
    fs::File,
    io,
    os::unix::ffi::OsStringExt,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

/// The files one client has open over a prepared filesystem.
pub struct Session {
    filesystem: Arc<PreparedFilesystem>,
    files: DashMap<u64, Arc<dyn OpenFile>>,
    next: AtomicU64,
}
impl Session {
    pub fn new(filesystem: Arc<PreparedFilesystem>) -> Self {
        Self {
            filesystem,
            files: DashMap::new(),
            next: AtomicU64::new(1),
        }
    }

    /// Answers one request frame, with the host file a `Direct` open hands over.
    pub fn handle(&self, data: &[u8]) -> io::Result<(Vec<u8>, Option<File>)> {
        self.respond(Frame::decode(data)?)
    }

    /// Answers one decoded request, with the host file a `Direct` open hands over.
    pub fn respond(&self, request: Request) -> io::Result<(Vec<u8>, Option<File>)> {
        match request {
            Request::Read {
                handle,
                offset,
                length,
            } => match self.read_raw(handle, offset, length) {
                Ok(reply) => Ok((reply, None)),
                Err(error) => Ok((
                    Frame::encode_reply(&Response::Error(Self::errno(error)))?,
                    None,
                )),
            },
            request => {
                let (response, file) = match self.dispatch(request) {
                    Ok(result) => result,
                    Err(error) => (Response::Error(Self::errno(error)), None),
                };
                Ok((Frame::encode_reply(&response)?, file))
            }
        }
    }

    pub fn errno(error: VfsError) -> i32 {
        match error {
            VfsError::Io(error) => error.raw_os_error().unwrap_or(libc::EIO),
            VfsError::NotFound(_) => libc::ENOENT,
            VfsError::AlreadyExists(_) => libc::EEXIST,
            VfsError::NotDirectory(_) => libc::ENOTDIR,
            VfsError::IsDirectory(_) => libc::EISDIR,
            VfsError::DirectoryNotEmpty(_) => libc::ENOTEMPTY,
            VfsError::PermissionDenied(_) | VfsError::AuthorityExceeded { .. } => libc::EACCES,
            VfsError::CrossDevice => libc::EXDEV,
            VfsError::StaleNode => libc::ESTALE,
            VfsError::Unsupported(_) => libc::ENOTSUP,
            _ => libc::EINVAL,
        }
    }

    /// Hands an open file over to its caller, which then owns its flush.
    pub fn take(&self, handle: u64) -> Option<Arc<dyn OpenFile>> {
        self.files.remove(&handle).map(|(_, file)| file)
    }

    fn read_raw(&self, handle: u64, offset: u64, length: usize) -> VfsResult<Vec<u8>> {
        let file = self
            .files
            .get(&handle)
            .map(|entry| entry.value().clone())
            .ok_or(VfsError::StaleNode)?;
        let capped = length.min(MAX_IO);
        let mut reply = vec![0u8; 1 + capped];
        reply[0] = REPLY_DATA;
        let count = file.read(offset, &mut reply[1..])?;
        reply.truncate(1 + count);
        Ok(reply)
    }

    fn wire_time(value: Timestamp) -> WireTime {
        WireTime {
            secs: value.secs,
            nanos: value.nanos,
        }
    }

    fn attributes(&self, path: &VfsPathBuf, metadata: &Metadata) -> VfsResult<Attributes> {
        if let Some(target) = self.filesystem.mount_symlink_target(path)? {
            return Ok(Attributes {
                kind: ItemKind::Symlink,
                size: target.into_os_string().into_vec().len() as u64,
                mode: 0o777,
                immutable: true,
                volatile: false,
                modified: Self::wire_time(metadata.timestamps.modified),
                changed: Self::wire_time(metadata.timestamps.changed),
                created: Self::wire_time(metadata.timestamps.created),
            });
        }
        let kind = match metadata.kind {
            FileKind::Directory => ItemKind::Directory,
            FileKind::File => ItemKind::File,
        };
        let mode = u32::from(self.filesystem.unix_mode(path, metadata));
        let immutable = self.filesystem.immutable(path, metadata.kind);
        let volatile = self
            .filesystem
            .compiled()
            .resolve(path)
            .is_some_and(|binding| *binding.kind().origin() == ResourceOrigin::Memory);
        Ok(Attributes {
            kind,
            size: metadata.len,
            mode,
            immutable,
            volatile,
            modified: Self::wire_time(metadata.timestamps.modified),
            changed: Self::wire_time(metadata.timestamps.changed),
            created: Self::wire_time(metadata.timestamps.created),
        })
    }
    fn stat(&self, path: &VfsPathBuf) -> VfsResult<Attributes> {
        self.attributes(path, &self.filesystem.metadata(path)?)
    }
    fn parent(path: &VfsPathBuf) -> VfsPathBuf {
        path.parent().unwrap_or_else(VfsPathBuf::root)
    }
    fn dispatch(&self, request: Request) -> VfsResult<(Response, Option<File>)> {
        match request {
            Request::Stat { path } => Ok((
                Response::Attributes(self.stat(&VfsPathBuf::from_units(path)?)?),
                None,
            )),
            Request::ReadLink { path } => {
                let path = VfsPathBuf::from_units(path)?;
                let target = self
                    .filesystem
                    .mount_symlink_target(&path)?
                    .ok_or_else(|| {
                        VfsError::Unsupported(format!(
                            "{} is not a symbolic link",
                            path.to_string_lossy()
                        ))
                    })?;
                Ok((Response::Link(target.into_os_string().into_vec()), None))
            }
            Request::List { path } => {
                let path = VfsPathBuf::from_units(path)?;
                let mut entries = Vec::new();
                for entry in self.filesystem.read_dir(&path)? {
                    let child = path.as_path().join(&entry.name);
                    entries.push(Entry {
                        name: entry.name.as_slice().to_vec(),
                        attributes: self.attributes(&child, &entry.metadata)?,
                    });
                }
                Ok((Response::Entries(entries), None))
            }
            Request::Open {
                path,
                read,
                write,
                direct,
            } => {
                let file = self.filesystem.open(
                    &VfsPathBuf::from_units(path)?,
                    OpenOptions {
                        read,
                        write,
                        truncate: false,
                    },
                )?;
                if direct
                    && let Some(cloned) =
                        file.host_file(write).and_then(|host| host.try_clone().ok())
                {
                    return Ok((Response::Direct, Some(cloned)));
                }
                let id = self.next.fetch_add(1, Ordering::Relaxed);
                self.files.insert(id, Arc::from(file));
                Ok((Response::Handle(id), None))
            }
            Request::Write {
                handle,
                offset,
                data,
            } => {
                if data.len() > MAX_IO {
                    return Err(VfsError::Io(io::Error::from_raw_os_error(libc::E2BIG)));
                }
                let file = self
                    .files
                    .get(&handle)
                    .map(|entry| entry.value().clone())
                    .ok_or(VfsError::StaleNode)?;
                Ok((Response::Count(file.write(offset, &data)?), None))
            }
            Request::Close { handle } => {
                if let Some((_, file)) = self.files.remove(&handle) {
                    file.flush()?;
                }
                Ok((Response::Done, None))
            }
            Request::SetAttributes {
                path,
                size,
                readonly,
            } => {
                let path = VfsPathBuf::from_units(path)?;
                if size.is_some() || readonly.is_some() {
                    self.filesystem.set_metadata(
                        &path,
                        MetadataChanges {
                            len: size,
                            readonly,
                        },
                    )?;
                }
                Ok((Response::Attributes(self.stat(&path)?), None))
            }
            Request::Sync => Ok((self.sync()?, None)),
            other => Ok((Response::Changed(self.change(other)?), None)),
        }
    }
    fn change(&self, request: Request) -> VfsResult<Change> {
        match request {
            Request::Create {
                path,
                directory,
                size,
                readonly,
            } => {
                let path = VfsPathBuf::from_units(path)?;
                if directory {
                    self.filesystem.create_dir(&path)?;
                } else {
                    self.filesystem
                        .create_file(&path, CreateOptions { exclusive: true })?;
                }
                if size.is_some() || readonly.is_some() {
                    self.filesystem.set_metadata(
                        &path,
                        MetadataChanges {
                            len: size,
                            readonly,
                        },
                    )?;
                }
                Ok(Change {
                    item: self.stat(&path)?,
                    directory: self.stat(&Self::parent(&path))?,
                    destination: None,
                    replaced: None,
                })
            }
            Request::Remove { path, directory } => {
                let path = VfsPathBuf::from_units(path)?;
                let item = self.stat(&path)?;
                self.filesystem.remove(
                    &path,
                    if directory {
                        RemoveKind::Directory
                    } else {
                        RemoveKind::File
                    },
                )?;
                Ok(Change {
                    item,
                    directory: self.stat(&Self::parent(&path))?,
                    destination: None,
                    replaced: None,
                })
            }
            Request::Rename {
                source,
                target,
                replace,
            } => {
                let source = VfsPathBuf::from_units(source)?;
                let target = VfsPathBuf::from_units(target)?;
                let replaced = if replace && source != target {
                    self.stat(&target).ok()
                } else {
                    None
                };
                if source != target {
                    self.filesystem
                        .rename_with_options(&source, &target, replace)?;
                }
                Ok(Change {
                    item: self.stat(&target)?,
                    directory: self.stat(&Self::parent(&source))?,
                    destination: Some(self.stat(&Self::parent(&target))?),
                    replaced,
                })
            }
            _ => unreachable!("non-mutating request handled in dispatch"),
        }
    }
    fn sync(&self) -> VfsResult<Response> {
        let files: Vec<_> = self
            .files
            .iter()
            .map(|entry| entry.value().clone())
            .collect();
        for file in files {
            file.sync()?;
        }
        Ok(Response::Done)
    }
}
