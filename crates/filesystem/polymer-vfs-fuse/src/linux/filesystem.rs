use super::{OrErrno, inodes::InodeTable};
use dashmap::DashMap;
use fuser::{
    Errno, FileAttr, FileHandle, FileType, Filesystem, FopenFlags, Generation, INodeNo, InitFlags,
    KernelConfig, LockOwner, OpenAccMode, OpenFlags, RenameFlags, ReplyAttr, ReplyCreate,
    ReplyData, ReplyDirectory, ReplyDirectoryPlus, ReplyEmpty, ReplyEntry, ReplyOpen, ReplyStatfs,
    ReplyWrite, Request, TimeOrNow, WriteFlags,
};
use polymer_vfs::{
    CreateOptions, FileKind, Metadata, MetadataChanges, OpenFile, OpenOptions, Permissions,
    PreparedFilesystem, RemoveKind, Timestamp, VfsComponent, VfsPathBuf,
};
use std::{
    ffi::OsStr,
    io,
    os::unix::ffi::OsStrExt,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const TTL: Duration = Duration::from_secs(1);
const IMMUTABLE_TTL: Duration = Duration::from_secs(60 * 60);
const MAX_BACKGROUND: u16 = 256;
const CAPABILITIES: [InitFlags; 8] = [
    InitFlags::FUSE_PARALLEL_DIROPS,
    InitFlags::FUSE_DO_READDIRPLUS,
    InitFlags::FUSE_READDIRPLUS_AUTO,
    InitFlags::FUSE_WRITEBACK_CACHE,
    InitFlags::FUSE_AUTO_INVAL_DATA,
    InitFlags::FUSE_ASYNC_DIO,
    InitFlags::FUSE_ATOMIC_O_TRUNC,
    InitFlags::FUSE_DIRECT_IO_ALLOW_MMAP,
];
const BLOCK_SIZE: u32 = 4096;
const VOLUME_BLOCKS: u64 = (1 << 40) / BLOCK_SIZE as u64;
const UNKNOWN_INO: INodeNo = INodeNo(0xffff_ffff);

struct ListedEntry {
    ino: INodeNo,
    path: Option<VfsPathBuf>,
    metadata: Metadata,
    name: Vec<u8>,
}

struct Entry {
    attr: FileAttr,
    ttl: Duration,
}

pub(super) struct PolymerFuse {
    filesystem: Arc<PreparedFilesystem>,
    inodes: InodeTable,
    files: DashMap<u64, Arc<dyn OpenFile>>,
    directories: DashMap<u64, Arc<[ListedEntry]>>,
    next_handle: AtomicU64,
    uid: u32,
    gid: u32,
}

impl PolymerFuse {
    pub(super) fn new(filesystem: Arc<PreparedFilesystem>) -> Self {
        Self {
            filesystem,
            inodes: InodeTable::new(),
            files: DashMap::new(),
            directories: DashMap::new(),
            next_handle: AtomicU64::new(1),
            uid: unsafe { libc::getuid() },
            gid: unsafe { libc::getgid() },
        }
    }

    fn child(&self, parent: INodeNo, name: &OsStr) -> Result<VfsPathBuf, Errno> {
        let name = VfsComponent::from_units(name.as_bytes().to_vec()).or_errno()?;
        Ok(self.inodes.path(parent)?.as_path().join(&name))
    }

    fn file(&self, fh: FileHandle) -> Result<Arc<dyn OpenFile>, Errno> {
        self.files
            .get(&fh.0)
            .map(|file| file.clone())
            .ok_or(Errno::EBADF)
    }

    fn system_time(timestamp: Timestamp) -> SystemTime {
        let seconds = Duration::from_secs(timestamp.secs.unsigned_abs());
        let base = if timestamp.secs >= 0 {
            UNIX_EPOCH + seconds
        } else {
            UNIX_EPOCH - seconds
        };
        base + Duration::from_nanos(u64::from(timestamp.nanos))
    }

    fn attr(&self, ino: INodeNo, path: &VfsPathBuf, metadata: &Metadata) -> Entry {
        let directory = metadata.kind == FileKind::Directory;
        let modified = Self::system_time(metadata.timestamps.modified);
        let ttl = if self.filesystem.immutable(path, metadata.kind) {
            IMMUTABLE_TTL
        } else {
            TTL
        };
        let attr = FileAttr {
            ino,
            size: metadata.len,
            blocks: metadata.len.div_ceil(512),
            atime: modified,
            mtime: modified,
            ctime: Self::system_time(metadata.timestamps.changed),
            crtime: Self::system_time(metadata.timestamps.created),
            kind: Self::file_type(metadata),
            perm: self.filesystem.unix_mode(path, metadata),
            nlink: if directory { 2 } else { 1 },
            uid: self.uid,
            gid: self.gid,
            rdev: 0,
            blksize: BLOCK_SIZE,
            flags: 0,
        };
        Entry { attr, ttl }
    }

    fn remember(&self, path: &VfsPathBuf) -> Result<Entry, Errno> {
        let metadata = self.filesystem.metadata(path).or_errno()?;
        Ok(self.attr(self.inodes.remember(path), path, &metadata))
    }

    fn metadata(&self, path: &VfsPathBuf, fh: Option<FileHandle>) -> Result<Metadata, Errno> {
        match fh.map(|fh| self.file(fh)).transpose()? {
            Some(file) => file.metadata().or_errno(),
            None => self.filesystem.metadata(path).or_errno(),
        }
    }

    fn open_path(
        &self,
        path: &VfsPathBuf,
        flags: OpenFlags,
    ) -> Result<(Box<dyn OpenFile>, Permissions), Errno> {
        let access = flags.acc_mode();
        let readable = self
            .filesystem
            .compiled()
            .resolve(path)
            .is_none_or(|binding| binding.permissions().can_read());
        let options = OpenOptions {
            read: readable || access != OpenAccMode::O_WRONLY,
            write: access != OpenAccMode::O_RDONLY,
            truncate: flags.0 & libc::O_TRUNC != 0,
        };
        let (_, file, permissions) = self
            .filesystem
            .open_with_metadata(path, options)
            .or_errno()?;
        Ok((file.ok_or(Errno::EISDIR)?, permissions))
    }

    fn insert_file(
        &self,
        path: &VfsPathBuf,
        file: Box<dyn OpenFile>,
        permissions: Permissions,
        flags: OpenFlags,
    ) -> (FileHandle, FopenFlags) {
        let fh = self.next_handle.fetch_add(1, Ordering::Relaxed);
        self.files.insert(fh, Arc::from(file));
        let mut fopen = if permissions.contains(Permissions::FLUSH) {
            FopenFlags::FOPEN_DIRECT_IO | FopenFlags::FOPEN_PARALLEL_DIRECT_WRITES
        } else if self.filesystem.immutable(path, FileKind::File) {
            FopenFlags::FOPEN_KEEP_CACHE
        } else {
            FopenFlags::empty()
        };
        if flags.acc_mode() == OpenAccMode::O_RDONLY {
            fopen |= FopenFlags::FOPEN_NOFLUSH;
        }
        (FileHandle(fh), fopen)
    }

    fn set_attr(
        &self,
        ino: INodeNo,
        mode: Option<u32>,
        size: Option<u64>,
        fh: Option<FileHandle>,
    ) -> Result<Entry, Errno> {
        let path = self.inodes.path(ino)?;
        if let Some(len) = size {
            match fh.map(|fh| self.file(fh)).transpose()? {
                Some(file) => file.truncate(len),
                None => self.filesystem.set_metadata(
                    &path,
                    MetadataChanges {
                        len: Some(len),
                        readonly: None,
                    },
                ),
            }
            .or_errno()?;
        }
        let mut metadata = self.metadata(&path, fh)?;
        let readonly = mode.map(|mode| mode & 0o222 == 0);
        if readonly.is_some_and(|readonly| readonly != metadata.readonly) {
            self.filesystem
                .set_metadata(
                    &path,
                    MetadataChanges {
                        len: None,
                        readonly,
                    },
                )
                .or_errno()?;
            metadata = self.metadata(&path, fh)?;
        }
        Ok(self.attr(ino, &path, &metadata))
    }

    fn create_file(
        &self,
        parent: INodeNo,
        name: &OsStr,
        flags: i32,
    ) -> Result<(Entry, FileHandle, FopenFlags), Errno> {
        let path = self.child(parent, name)?;
        let exclusive = flags & libc::O_EXCL != 0;
        self.filesystem
            .create_file(&path, CreateOptions { exclusive })
            .or_errno()?;
        let opened = self.open_path(&path, OpenFlags(flags)).and_then(|opened| {
            let metadata = opened.0.metadata().or_errno()?;
            Ok((opened, metadata))
        });
        let ((file, permissions), metadata) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                let _ = self.filesystem.remove(&path, RemoveKind::File);
                return Err(error);
            }
        };
        let entry = self.attr(self.inodes.remember(&path), &path, &metadata);
        let (fh, fopen) = self.insert_file(&path, file, permissions, OpenFlags(flags));
        Ok((entry, fh, fopen))
    }

    fn remove(&self, parent: INodeNo, name: &OsStr, kind: RemoveKind) -> Result<(), Errno> {
        let path = self.child(parent, name)?;
        self.filesystem.remove(&path, kind).or_errno()?;
        self.inodes.unlink(&path);
        Ok(())
    }

    fn list(&self, ino: INodeNo) -> Result<Arc<[ListedEntry]>, Errno> {
        let path = self.inodes.path(ino)?;
        let entries = self.filesystem.read_dir(&path).or_errno()?;
        let metadata = self.filesystem.metadata(&path).or_errno()?;
        let parent = path
            .parent()
            .and_then(|parent| self.inodes.known(&parent))
            .unwrap_or(UNKNOWN_INO);
        let mut listed = vec![
            ListedEntry {
                ino,
                path: None,
                metadata: metadata.clone(),
                name: b".".to_vec(),
            },
            ListedEntry {
                ino: parent,
                path: None,
                metadata,
                name: b"..".to_vec(),
            },
        ];
        listed.extend(entries.into_iter().map(|entry| ListedEntry {
            ino: UNKNOWN_INO,
            path: Some(path.as_path().join(&entry.name)),
            name: entry.name.as_slice().to_vec(),
            metadata: entry.metadata,
        }));
        Ok(listed.into())
    }

    fn listing(&self, fh: FileHandle) -> Result<Arc<[ListedEntry]>, Errno> {
        self.directories
            .get(&fh.0)
            .map(|entries| entries.clone())
            .ok_or(Errno::EBADF)
    }

    fn file_type(metadata: &Metadata) -> FileType {
        match metadata.kind {
            FileKind::Directory => FileType::Directory,
            FileKind::File => FileType::RegularFile,
        }
    }

    fn add_plus(&self, reply: &mut ReplyDirectoryPlus, offset: u64, entry: &ListedEntry) -> bool {
        let name = OsStr::from_bytes(&entry.name);
        let Some(path) = &entry.path else {
            let attr = FileAttr {
                ino: entry.ino,
                ..self
                    .attr(entry.ino, &VfsPathBuf::root(), &entry.metadata)
                    .attr
            };
            return reply.add(
                entry.ino,
                offset,
                name,
                &Duration::ZERO,
                &attr,
                Generation(0),
            );
        };
        let ino = self.inodes.remember(path);
        let listed = self.attr(ino, path, &entry.metadata);
        let full = reply.add(ino, offset, name, &listed.ttl, &listed.attr, Generation(0));
        if full {
            self.inodes.forget(ino, 1);
        }
        full
    }

    fn read_exact(file: &dyn OpenFile, offset: u64, size: u32) -> Result<Vec<u8>, Errno> {
        let mut buffer = vec![0; size as usize];
        let mut filled = 0;
        while filled < buffer.len() {
            let read = file
                .read(offset + filled as u64, &mut buffer[filled..])
                .or_errno()?;
            if read == 0 {
                break;
            }
            filled += read;
        }
        buffer.truncate(filled);
        Ok(buffer)
    }
}

impl Filesystem for PolymerFuse {
    fn init(&mut self, _req: &Request, config: &mut KernelConfig) -> io::Result<()> {
        for capability in CAPABILITIES {
            if let Err(refused) = config.add_capabilities(capability) {
                tracing::debug!(?refused, "FUSE capability unavailable");
            }
        }
        if let Err(max) = config.set_max_readahead(u32::MAX) {
            let _ = config.set_max_readahead(max);
        }
        let _ = config.set_max_background(MAX_BACKGROUND);
        Ok(())
    }

    fn lookup(&self, _req: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEntry) {
        let Ok(path) = self.child(parent, name) else {
            return reply.error(Errno::EINVAL);
        };
        match self.remember(&path) {
            Ok(entry) => reply.entry(&entry.ttl, &entry.attr, Generation(0)),
            Err(Errno::ENOENT) => {
                let missing = FileAttr {
                    ino: INodeNo(0),
                    ..self.attr(INodeNo(0), &path, &Metadata::file(0, true)).attr
                };
                reply.entry(&TTL, &missing, Generation(0));
            }
            Err(error) => reply.error(error),
        }
    }

    fn forget(&self, _req: &Request, ino: INodeNo, nlookup: u64) {
        self.inodes.forget(ino, nlookup);
    }

    fn getattr(&self, _req: &Request, ino: INodeNo, fh: Option<FileHandle>, reply: ReplyAttr) {
        let entry = self.inodes.path(ino).and_then(|path| {
            let metadata = self.metadata(&path, fh)?;
            Ok(self.attr(ino, &path, &metadata))
        });
        match entry {
            Ok(entry) => reply.attr(&entry.ttl, &entry.attr),
            Err(error) => reply.error(error),
        }
    }

    fn setattr(
        &self,
        _req: &Request,
        ino: INodeNo,
        mode: Option<u32>,
        _uid: Option<u32>,
        _gid: Option<u32>,
        size: Option<u64>,
        _atime: Option<TimeOrNow>,
        _mtime: Option<TimeOrNow>,
        _ctime: Option<SystemTime>,
        fh: Option<FileHandle>,
        _crtime: Option<SystemTime>,
        _chgtime: Option<SystemTime>,
        _bkuptime: Option<SystemTime>,
        _flags: Option<fuser::BsdFileFlags>,
        _kill_suid_gid: bool,
        reply: ReplyAttr,
    ) {
        match self.set_attr(ino, mode, size, fh) {
            Ok(entry) => reply.attr(&entry.ttl, &entry.attr),
            Err(error) => reply.error(error),
        }
    }

    fn mkdir(
        &self,
        _req: &Request,
        parent: INodeNo,
        name: &OsStr,
        _mode: u32,
        _umask: u32,
        _owner: fuser::Owner,
        reply: ReplyEntry,
    ) {
        let created = self.child(parent, name).and_then(|path| {
            self.filesystem.create_dir(&path).or_errno()?;
            self.remember(&path)
        });
        match created {
            Ok(entry) => reply.entry(&entry.ttl, &entry.attr, Generation(0)),
            Err(error) => reply.error(error),
        }
    }

    fn unlink(&self, _req: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        match self.remove(parent, name, RemoveKind::File) {
            Ok(()) => reply.ok(),
            Err(error) => reply.error(error),
        }
    }

    fn rmdir(&self, _req: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        match self.remove(parent, name, RemoveKind::Directory) {
            Ok(()) => reply.ok(),
            Err(error) => reply.error(error),
        }
    }

    fn rename(
        &self,
        _req: &Request,
        parent: INodeNo,
        name: &OsStr,
        newparent: INodeNo,
        newname: &OsStr,
        flags: RenameFlags,
        _owner: Option<fuser::Owner>,
        reply: ReplyEmpty,
    ) {
        if flags.intersects(RenameFlags::RENAME_EXCHANGE | RenameFlags::RENAME_WHITEOUT) {
            return reply.error(Errno::EINVAL);
        }
        let renamed = self.child(parent, name).and_then(|source| {
            let target = self.child(newparent, newname)?;
            let replace = !flags.contains(RenameFlags::RENAME_NOREPLACE);
            self.filesystem
                .rename_with_options(&source, &target, replace)
                .or_errno()?;
            self.inodes.rename(&source, &target);
            Ok(())
        });
        match renamed {
            Ok(()) => reply.ok(),
            Err(error) => reply.error(error),
        }
    }

    fn open(
        &self,
        _req: &Request,
        ino: INodeNo,
        flags: OpenFlags,
        _kill_suid_gid: bool,
        reply: ReplyOpen,
    ) {
        let opened = self.inodes.path(ino).and_then(|path| {
            let (file, permissions) = self.open_path(&path, flags)?;
            Ok(self.insert_file(&path, file, permissions, flags))
        });
        match opened {
            Ok((fh, fopen)) => reply.opened(fh, fopen),
            Err(error) => reply.error(error),
        }
    }

    fn read(
        &self,
        _req: &Request,
        _ino: INodeNo,
        fh: FileHandle,
        offset: u64,
        size: u32,
        _flags: OpenFlags,
        _lock_owner: Option<LockOwner>,
        reply: ReplyData,
    ) {
        match self
            .file(fh)
            .and_then(|file| Self::read_exact(file.as_ref(), offset, size))
        {
            Ok(data) => reply.data(&data),
            Err(error) => reply.error(error),
        }
    }

    fn write(
        &self,
        _req: &Request,
        _ino: INodeNo,
        fh: FileHandle,
        offset: u64,
        data: &[u8],
        _write_flags: WriteFlags,
        _flags: OpenFlags,
        _lock_owner: Option<LockOwner>,
        reply: ReplyWrite,
    ) {
        let written = self.file(fh).and_then(|file| {
            let written = file.write(offset, data).or_errno()?;
            u32::try_from(written).map_err(|_| Errno::EIO)
        });
        match written {
            Ok(written) => reply.written(written),
            Err(error) => reply.error(error),
        }
    }

    fn flush(
        &self,
        _req: &Request,
        _ino: INodeNo,
        fh: FileHandle,
        _lock_owner: LockOwner,
        reply: ReplyEmpty,
    ) {
        match self.file(fh).and_then(|file| file.flush().or_errno()) {
            Ok(()) => reply.ok(),
            Err(error) => reply.error(error),
        }
    }

    fn release(
        &self,
        _req: &Request,
        _ino: INodeNo,
        fh: FileHandle,
        _flags: OpenFlags,
        _lock_owner: Option<LockOwner>,
        _flush: bool,
        reply: ReplyEmpty,
    ) {
        if let Some((_, file)) = self.files.remove(&fh.0) {
            let _ = file.flush();
        }
        reply.ok();
    }

    fn fsync(
        &self,
        _req: &Request,
        _ino: INodeNo,
        fh: FileHandle,
        _datasync: bool,
        reply: ReplyEmpty,
    ) {
        match self.file(fh).and_then(|file| file.sync().or_errno()) {
            Ok(()) => reply.ok(),
            Err(error) => reply.error(error),
        }
    }

    fn opendir(&self, _req: &Request, ino: INodeNo, _flags: OpenFlags, reply: ReplyOpen) {
        let listed = self.inodes.path(ino).and_then(|path| {
            let entries = self.list(ino)?;
            let cached = self.filesystem.immutable(&path, FileKind::Directory);
            Ok((entries, cached))
        });
        match listed {
            Ok((entries, cached)) => {
                let fh = self.next_handle.fetch_add(1, Ordering::Relaxed);
                self.directories.insert(fh, entries);
                let fopen = if cached {
                    FopenFlags::FOPEN_CACHE_DIR | FopenFlags::FOPEN_KEEP_CACHE
                } else {
                    FopenFlags::empty()
                };
                reply.opened(FileHandle(fh), fopen);
            }
            Err(error) => reply.error(error),
        }
    }

    fn readdir(
        &self,
        _req: &Request,
        _ino: INodeNo,
        fh: FileHandle,
        offset: u64,
        mut reply: ReplyDirectory,
    ) {
        let entries = match self.listing(fh) {
            Ok(entries) => entries,
            Err(error) => return reply.error(error),
        };
        let start = usize::try_from(offset).unwrap_or(usize::MAX);
        for (index, entry) in entries.iter().enumerate().skip(start) {
            let ino = entry
                .path
                .as_ref()
                .and_then(|path| self.inodes.known(path))
                .unwrap_or(entry.ino);
            let kind = Self::file_type(&entry.metadata);
            let name = OsStr::from_bytes(&entry.name);
            if reply.add(ino, index as u64 + 1, kind, name) {
                break;
            }
        }
        reply.ok();
    }

    fn readdirplus(
        &self,
        _req: &Request,
        _ino: INodeNo,
        fh: FileHandle,
        offset: u64,
        mut reply: ReplyDirectoryPlus,
    ) {
        let entries = match self.listing(fh) {
            Ok(entries) => entries,
            Err(error) => return reply.error(error),
        };
        let start = usize::try_from(offset).unwrap_or(usize::MAX);
        for (index, entry) in entries.iter().enumerate().skip(start) {
            if self.add_plus(&mut reply, index as u64 + 1, entry) {
                break;
            }
        }
        reply.ok();
    }

    fn releasedir(
        &self,
        _req: &Request,
        _ino: INodeNo,
        fh: FileHandle,
        _flags: OpenFlags,
        reply: ReplyEmpty,
    ) {
        self.directories.remove(&fh.0);
        reply.ok();
    }

    fn fsyncdir(
        &self,
        _req: &Request,
        _ino: INodeNo,
        _fh: FileHandle,
        _datasync: bool,
        reply: ReplyEmpty,
    ) {
        reply.ok();
    }

    fn statfs(&self, _req: &Request, _ino: INodeNo, reply: ReplyStatfs) {
        reply.statfs(
            VOLUME_BLOCKS,
            VOLUME_BLOCKS,
            VOLUME_BLOCKS,
            0,
            0,
            BLOCK_SIZE,
            255,
            BLOCK_SIZE,
        );
    }

    fn create(
        &self,
        _req: &Request,
        parent: INodeNo,
        name: &OsStr,
        _mode: u32,
        _umask: u32,
        flags: i32,
        _kill_suid_gid: bool,
        _owner: fuser::Owner,
        reply: ReplyCreate,
    ) {
        match self.create_file(parent, name, flags) {
            Ok((entry, fh, fopen)) => {
                reply.created(&entry.ttl, &entry.attr, Generation(0), fh, fopen);
            }
            Err(error) => reply.error(error),
        }
    }
}
