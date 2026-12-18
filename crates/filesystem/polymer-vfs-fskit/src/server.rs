use crate::wire::{
    Attributes, Change, Entry, Frame, ItemKind, MAX_IO, REPLY_DATA, Request, Response, WireTime,
};
use dashmap::DashMap;
use parking_lot::Mutex;
use polymer_ipc::xpc::{Connection, Listener};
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
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
};

pub(crate) struct Server {
    pub token: [u8; 32],
    listener: Listener,
    stopping: Arc<AtomicBool>,
    connection: Arc<Mutex<Option<Connection>>>,
    worker: Option<JoinHandle<()>>,
}
impl Server {
    pub fn start(filesystem: Arc<PreparedFilesystem>) -> io::Result<Self> {
        let token: [u8; 32] = rand::random();
        let name: String = token.iter().map(|byte| format!("{byte:02x}")).collect();
        let listener = Listener::bind(&name)?;
        let stopping = Arc::new(AtomicBool::new(false));
        let connection = Arc::new(Mutex::new(None));
        let stop = stopping.clone();
        let peer = connection.clone();
        let acceptor = listener.clone();
        let worker = thread::Builder::new()
            .name("polymer-fskit".into())
            .spawn(move || {
                while let Ok(connection) = acceptor.accept() {
                    *peer.lock() = Some(connection.clone());
                    if stop.load(Ordering::Acquire) {
                        connection.close();
                        break;
                    }
                    let session = Session {
                        filesystem: filesystem.clone(),
                        files: DashMap::new(),
                        next: AtomicU64::new(1),
                    };
                    let workers =
                        thread::available_parallelism().map_or(4, |n| n.get().clamp(2, 8));
                    thread::scope(|scope| {
                        for index in 1..workers {
                            let session = &session;
                            let connection = &connection;
                            let _ = thread::Builder::new()
                                .name(format!("polymer-fskit-{index}"))
                                .spawn_scoped(scope, move || {
                                    if session.serve(connection).is_err() {
                                        connection.close();
                                    }
                                });
                        }
                        if session.serve(&connection).is_err() {
                            connection.close();
                        }
                    });
                    connection.close();
                    peer.lock().take();
                }
            })?;
        Ok(Self {
            token,
            listener,
            stopping,
            connection,
            worker: Some(worker),
        })
    }
    fn errno(error: VfsError) -> i32 {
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
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        self.listener.close();
        if let Some(connection) = self.connection.lock().take() {
            connection.close();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
struct Session {
    filesystem: Arc<PreparedFilesystem>,
    files: DashMap<u64, Arc<dyn OpenFile>>,
    next: AtomicU64,
}
impl Session {
    fn serve(&self, connection: &Connection) -> io::Result<()> {
        loop {
            let call = connection.receive_call(None)?;
            let request = Frame::decode(&call.data)?;
            match request {
                Request::Read {
                    handle,
                    offset,
                    length,
                } => match self.read_raw(handle, offset, length) {
                    Ok(reply) => call.reply(&reply),
                    Err(error) => {
                        call.reply(&Frame::encode_reply(&Response::Error(Server::errno(
                            error,
                        )))?);
                    }
                },
                request => {
                    let (response, file) = match self.dispatch(request) {
                        Ok(result) => result,
                        Err(error) => (Response::Error(Server::errno(error)), None),
                    };
                    call.reply_with_file(&Frame::encode_reply(&response)?, file);
                }
            }
        }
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
        let binding = self.filesystem.compiled().resolve(path);
        let permissions = binding.map(|binding| binding.permissions());
        let kind = match metadata.kind {
            FileKind::Directory => ItemKind::Directory,
            FileKind::File => ItemKind::File,
        };
        let directory = kind == ItemKind::Directory;
        let readable = permissions.is_none_or(|p| p.can_read());
        let writable = !metadata.readonly && permissions.is_some_and(|p| p.can_write());
        let executable = directory || permissions.is_some_and(|p| p.can_execute());
        let mode = (u32::from(readable) * 0o444)
            | (u32::from(writable) * 0o222)
            | (u32::from(executable) * 0o111);
        let immutable = binding.is_some_and(|binding| {
            !binding.permissions().can_write()
                && matches!(
                    binding.kind().origin(),
                    ResourceOrigin::Cache(_)
                        | ResourceOrigin::Package(_)
                        | ResourceOrigin::Asar(_)
                        | ResourceOrigin::HostFile
                )
        }) && (kind != ItemKind::Directory
            || !self.filesystem.compiled().has_descendant(path));
        let volatile =
            binding.is_some_and(|binding| *binding.kind().origin() == ResourceOrigin::Memory);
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
