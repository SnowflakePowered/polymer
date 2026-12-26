use super::{DIRECTORIES, OPENED, VFS, Vfs};
use libc::{c_char, c_int, dirent};
use polymer_vfs_server::{
    UnixClient,
    wire::{Attributes, Frame, ItemKind, Request, Response, WireTime},
};
use rustix::io::Errno;
use std::{
    cell::RefCell,
    os::fd::{IntoRawFd, OwnedFd},
};

thread_local! {
    static CLIENT: RefCell<Option<UnixClient>> = const { RefCell::new(None) };
}

/// Requests to the main process's filesystem server.
pub(super) struct Remote;

impl Remote {
    pub(super) const DEVICE: u64 = 0x706f_6c79;

    pub(super) fn call(request: &Request) -> Result<(Response, Option<OwnedFd>), Errno> {
        let vfs = VFS
            .get()
            .expect("remote paths need a configured filesystem");
        let frame = Frame::encode(request).map_err(|_| Errno::INVAL)?;
        let (reply, descriptor) = CLIENT.with_borrow_mut(|client| {
            if client.is_none() {
                *client =
                    Some(UnixClient::connect(&vfs.socket).map_err(|error| Self::errno(&error))?);
            }
            let result = client.as_mut().expect("connected above").call(&frame);
            if result.is_err() {
                *client = None;
            }
            result.map_err(|error| Self::errno(&error))
        })?;
        match Frame::decode_reply(&reply).map_err(|_| Errno::IO)? {
            Response::Error(code) => Err(Errno::from_raw_os_error(code)),
            response => Ok((response, descriptor)),
        }
    }

    fn errno(error: &std::io::Error) -> Errno {
        Errno::from_raw_os_error(error.raw_os_error().unwrap_or(libc::EIO))
    }

    pub(super) fn units(path: &str) -> Vec<u8> {
        path.as_bytes().to_vec()
    }

    pub(super) fn stat(path: &str) -> Result<Attributes, Errno> {
        match Self::call(&Request::Stat {
            path: Self::units(path),
        })? {
            (Response::Attributes(attributes), _) => Ok(attributes),
            _ => Err(Errno::IO),
        }
    }

    pub(super) fn change(request: &Request) -> Result<(), Errno> {
        match Self::call(request)? {
            (Response::Changed(_) | Response::Attributes(_) | Response::Done, _) => Ok(()),
            _ => Err(Errno::IO),
        }
    }

    /// Stands in for the VFS directory at `path` where a descriptor is needed: the endpoint
    /// root is a real, empty directory, and `*at` calls resolve against `path`.
    pub(super) fn directory_descriptor(path: &str, flags: c_int) -> Result<c_int, Errno> {
        let root = Vfs::endpoint_root();
        match unsafe {
            libc::open(
                root.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | (flags & libc::O_CLOEXEC),
            )
        } {
            -1 => Err(Errno::from_raw_os_error(unsafe { *libc::__errno() })),
            descriptor => {
                DIRECTORIES.insert(descriptor, path.to_owned());
                Ok(descriptor)
            }
        }
    }

    pub(super) fn open(path: &str, flags: c_int) -> Result<c_int, Errno> {
        let access = flags & libc::O_ACCMODE;
        let (read, write) = (access != libc::O_WRONLY, access != libc::O_RDONLY);
        match Self::stat(path) {
            Ok(_) if flags & libc::O_CREAT != 0 && flags & libc::O_EXCL != 0 => {
                return Err(Errno::EXIST);
            }
            Ok(attributes) if attributes.kind == ItemKind::Directory => {
                return match write {
                    true => Err(Errno::ISDIR),
                    false => Self::directory_descriptor(path, flags),
                };
            }
            Ok(_) => {}
            Err(Errno::NOENT) if flags & libc::O_CREAT != 0 => Self::change(&Request::Create {
                path: Self::units(path),
                directory: false,
                size: None,
                readonly: None,
            })?,
            Err(error) => return Err(error),
        }
        if write && flags & libc::O_TRUNC != 0 {
            Self::change(&Request::SetAttributes {
                path: Self::units(path),
                size: Some(0),
                readonly: None,
            })?;
        }
        let request = Request::Open {
            path: Self::units(path),
            read,
            write,
            direct: true,
        };
        let (Response::Direct, Some(descriptor)) = Self::call(&request)? else {
            return Err(Errno::IO);
        };
        if let Ok(file) = rustix::fs::fstat(&descriptor) {
            OPENED.insert((file.st_dev, file.st_ino), path.to_owned());
        }
        let descriptor = descriptor.into_raw_fd();
        DIRECTORIES.remove(&descriptor);
        let status = flags & (libc::O_APPEND | libc::O_NONBLOCK);
        if status != 0 {
            unsafe { libc::fcntl(descriptor, libc::F_SETFL, status) };
        }
        if flags & libc::O_CLOEXEC == 0 {
            unsafe { libc::fcntl(descriptor, libc::F_SETFD, 0) };
        }
        Ok(descriptor)
    }

    pub(super) fn inode(path: &str) -> u64 {
        path.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
    }

    fn mode(attributes: &Attributes) -> u32 {
        let kind = match attributes.kind {
            ItemKind::File => libc::S_IFREG,
            ItemKind::Directory => libc::S_IFDIR,
            ItemKind::Symlink => libc::S_IFLNK,
        };
        kind | (attributes.mode & 0o7777)
    }

    pub(super) fn fill_stat(path: &str, attributes: &Attributes, out: *mut libc::stat) {
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        stat.st_dev = Self::DEVICE;
        stat.st_ino = Self::inode(path);
        stat.st_mode = Self::mode(attributes);
        stat.st_nlink = 1;
        stat.st_uid = unsafe { libc::getuid() };
        stat.st_gid = unsafe { libc::getgid() };
        stat.st_size = attributes.size as i64;
        stat.st_blksize = 4096;
        stat.st_blocks = attributes.size.div_ceil(512) as i64;
        stat.st_atime = attributes.modified.secs;
        stat.st_atime_nsec = attributes.modified.nanos.into();
        stat.st_mtime = attributes.modified.secs;
        stat.st_mtime_nsec = attributes.modified.nanos.into();
        stat.st_ctime = attributes.changed.secs;
        stat.st_ctime_nsec = attributes.changed.nanos.into();
        unsafe { out.write(stat) };
    }

    fn timestamp(time: &WireTime) -> libc::statx_timestamp {
        let mut timestamp: libc::statx_timestamp = unsafe { std::mem::zeroed() };
        timestamp.tv_sec = time.secs;
        timestamp.tv_nsec = time.nanos;
        timestamp
    }

    pub(super) fn fill_statx(path: &str, attributes: &Attributes, out: *mut libc::statx) {
        let mut statx: libc::statx = unsafe { std::mem::zeroed() };
        statx.stx_mask = libc::STATX_BASIC_STATS | libc::STATX_BTIME;
        statx.stx_blksize = 4096;
        statx.stx_nlink = 1;
        statx.stx_uid = unsafe { libc::getuid() };
        statx.stx_gid = unsafe { libc::getgid() };
        statx.stx_mode = Self::mode(attributes) as u16;
        statx.stx_ino = Self::inode(path);
        statx.stx_size = attributes.size;
        statx.stx_blocks = attributes.size.div_ceil(512);
        statx.stx_atime = Self::timestamp(&attributes.modified);
        statx.stx_btime = Self::timestamp(&attributes.created);
        statx.stx_ctime = Self::timestamp(&attributes.changed);
        statx.stx_mtime = Self::timestamp(&attributes.modified);
        statx.stx_dev_major = (Self::DEVICE >> 8) as u32;
        statx.stx_dev_minor = (Self::DEVICE & 0xff) as u32;
        unsafe { out.write(statx) };
    }

    fn entry(name: &[u8], kind: ItemKind, inode: u64, offset: usize) -> dirent {
        let mut entry: dirent = unsafe { std::mem::zeroed() };
        entry.d_ino = inode;
        entry.d_off = offset as i64;
        entry.d_reclen = std::mem::size_of::<dirent>() as u16;
        entry.d_type = match kind {
            ItemKind::File => libc::DT_REG,
            ItemKind::Directory => libc::DT_DIR,
            ItemKind::Symlink => libc::DT_LNK,
        };
        for (slot, byte) in entry.d_name.iter_mut().zip(name.iter().take(255)) {
            *slot = *byte as c_char;
        }
        entry
    }

    pub(super) fn list(path: &str) -> Result<Vec<dirent>, Errno> {
        let (Response::Entries(entries), _) = Self::call(&Request::List {
            path: Self::units(path),
        })?
        else {
            return Err(Errno::IO);
        };
        let parent = path.trim_end_matches('/');
        let grandparent = parent.rsplit_once('/').map_or("/", |(head, _)| head);
        let mut listing = vec![
            Self::entry(b".", ItemKind::Directory, Self::inode(path), 1),
            Self::entry(b"..", ItemKind::Directory, Self::inode(grandparent), 2),
        ];
        for entry in entries {
            let child = format!("{parent}/{}", String::from_utf8_lossy(&entry.name));
            listing.push(Self::entry(
                &entry.name,
                entry.attributes.kind,
                Self::inode(&child),
                listing.len() + 1,
            ));
        }
        Ok(listing)
    }

    pub(super) fn remove(path: &str, directory: bool) -> Result<(), Errno> {
        Self::change(&Request::Remove {
            path: Self::units(path),
            directory,
        })
    }

    pub(super) fn rename(from: &str, to: &str, replace: bool) -> Result<(), Errno> {
        Self::change(&Request::Rename {
            source: Self::units(from),
            target: Self::units(to),
            replace,
        })
    }
}
