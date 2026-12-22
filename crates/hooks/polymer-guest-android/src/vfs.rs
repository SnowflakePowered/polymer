use crate::Logcat;
use dashmap::DashMap;
use libc::{DIR, FILE, c_char, c_int, c_long, c_uint, dirent, gid_t, mode_t, off_t, timespec, timeval, uid_t};
use polymer_hook::android::ImportDetour;
use polymer_vfs_server::{
    UnixClient,
    wire::{Attributes, Frame, ItemKind, Request, Response, WireTime},
};
use rustix::io::Errno;
use std::{
    cell::RefCell,
    ffi::{CStr, CString, c_void},
    os::fd::{IntoRawFd, OwnedFd},
    path::PathBuf,
    sync::{LazyLock, OnceLock},
};

/// Maps the hosted emulator's own identity directories to per-guest
/// directories, and serves paths under the endpoint from Polymer's server.
pub(crate) struct Vfs {
    identities: Vec<(String, String)>,
    excluded: Vec<String>,
    endpoint: String,
    socket: PathBuf,
}

static VFS: OnceLock<Vfs> = OnceLock::new();

enum Route {
    Local(Path),
    Remote(String),
}

struct Path {
    original: *const c_char,
    mapped: Option<CString>,
}

impl Path {
    fn as_ptr(&self) -> *const c_char {
        self.mapped.as_ref().map_or(self.original, |mapped| mapped.as_ptr())
    }
}

/// A directory stream synthesized from a `List` reply.
struct Listing {
    entries: Vec<dirent>,
    position: usize,
    descriptor: c_int,
}

/// The open listings, by the address each was handed out as a `DIR`.
static LISTINGS: LazyLock<DashMap<usize, Box<Listing>>> = LazyLock::new(DashMap::new);

/// The remote path of each descriptor that stands for a VFS directory, which `*at` calls resolve against.
static DIRECTORIES: LazyLock<DashMap<c_int, String>> = LazyLock::new(DashMap::new);

thread_local! {
    static CLIENT: RefCell<Option<UnixClient>> = const { RefCell::new(None) };
}

/// Requests to the main process's filesystem server.
struct Remote;

polymer_hook::chain_hooks! {
    #![order(reverse)]
    #![cfg_attr(target_os = "android", detour(ImportDetour<_>))]
    #[installer]
    pub(crate) struct VfsInstallation;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<OpenTerminalFn>::symbol(c"open") }), fallback = -1)]
    #[infix(Vfs::open)]
    pub(crate) unsafe extern "C" fn open(path: *const c_char, flags: c_int, mode: mode_t) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<Open2TerminalFn>::symbol(c"__open_2") }), fallback = -1)]
    #[infix(Vfs::open_2)]
    pub(crate) unsafe extern "C" fn open_2(path: *const c_char, flags: c_int) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<OpenatTerminalFn>::symbol(c"openat") }), fallback = -1)]
    #[infix(Vfs::openat)]
    pub(crate) unsafe extern "C" fn openat(directory: c_int, path: *const c_char, flags: c_int, mode: mode_t) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<Openat2TerminalFn>::symbol(c"__openat_2") }), fallback = -1)]
    #[infix(Vfs::openat_2)]
    pub(crate) unsafe extern "C" fn openat_2(directory: c_int, path: *const c_char, flags: c_int) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<CreatTerminalFn>::symbol(c"creat") }), fallback = -1)]
    #[infix(Vfs::creat)]
    pub(crate) unsafe extern "C" fn creat(path: *const c_char, mode: mode_t) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<FopenTerminalFn>::symbol(c"fopen") }), fallback = std::ptr::null_mut())]
    #[infix(Vfs::fopen)]
    pub(crate) unsafe extern "C" fn fopen(path: *const c_char, mode: *const c_char) -> *mut FILE;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<FreopenTerminalFn>::symbol(c"freopen") }), fallback = std::ptr::null_mut())]
    #[infix(Vfs::freopen)]
    pub(crate) unsafe extern "C" fn freopen(path: *const c_char, mode: *const c_char, stream: *mut FILE) -> *mut FILE;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<StatTerminalFn>::symbol(c"stat") }), fallback = -1)]
    #[infix(Vfs::stat)]
    pub(crate) unsafe extern "C" fn stat(path: *const c_char, out: *mut libc::stat) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<LstatTerminalFn>::symbol(c"lstat") }), fallback = -1)]
    #[infix(Vfs::lstat)]
    pub(crate) unsafe extern "C" fn lstat(path: *const c_char, out: *mut libc::stat) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<Stat64TerminalFn>::symbol(c"stat64") }), fallback = -1)]
    #[infix(Vfs::stat64)]
    pub(crate) unsafe extern "C" fn stat64(path: *const c_char, out: *mut libc::stat) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<Lstat64TerminalFn>::symbol(c"lstat64") }), fallback = -1)]
    #[infix(Vfs::lstat64)]
    pub(crate) unsafe extern "C" fn lstat64(path: *const c_char, out: *mut libc::stat) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<FstatatTerminalFn>::symbol(c"fstatat") }), fallback = -1)]
    #[infix(Vfs::fstatat)]
    pub(crate) unsafe extern "C" fn fstatat(directory: c_int, path: *const c_char, out: *mut libc::stat, flags: c_int) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<StatxTerminalFn>::symbol(c"statx") }), fallback = -1)]
    #[infix(Vfs::statx)]
    pub(crate) unsafe extern "C" fn statx(directory: c_int, path: *const c_char, flags: c_int, mask: c_uint, out: *mut c_void) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<AccessTerminalFn>::symbol(c"access") }), fallback = -1)]
    #[infix(Vfs::access)]
    pub(crate) unsafe extern "C" fn access(path: *const c_char, mode: c_int) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<FaccessatTerminalFn>::symbol(c"faccessat") }), fallback = -1)]
    #[infix(Vfs::faccessat)]
    pub(crate) unsafe extern "C" fn faccessat(directory: c_int, path: *const c_char, mode: c_int, flags: c_int) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<MkstempTerminalFn>::symbol(c"mkstemp") }), fallback = -1)]
    #[infix(Vfs::mkstemp)]
    pub(crate) unsafe extern "C" fn mkstemp(template: *mut c_char) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<MkdirTerminalFn>::symbol(c"mkdir") }), fallback = -1)]
    #[infix(Vfs::mkdir)]
    pub(crate) unsafe extern "C" fn mkdir(path: *const c_char, mode: mode_t) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<MkdiratTerminalFn>::symbol(c"mkdirat") }), fallback = -1)]
    #[infix(Vfs::mkdirat)]
    pub(crate) unsafe extern "C" fn mkdirat(directory: c_int, path: *const c_char, mode: mode_t) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<UnlinkTerminalFn>::symbol(c"unlink") }), fallback = -1)]
    #[infix(Vfs::unlink)]
    pub(crate) unsafe extern "C" fn unlink(path: *const c_char) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<UnlinkatTerminalFn>::symbol(c"unlinkat") }), fallback = -1)]
    #[infix(Vfs::unlinkat)]
    pub(crate) unsafe extern "C" fn unlinkat(directory: c_int, path: *const c_char, flags: c_int) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<RmdirTerminalFn>::symbol(c"rmdir") }), fallback = -1)]
    #[infix(Vfs::rmdir)]
    pub(crate) unsafe extern "C" fn rmdir(path: *const c_char) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<RemoveTerminalFn>::symbol(c"remove") }), fallback = -1)]
    #[infix(Vfs::remove)]
    pub(crate) unsafe extern "C" fn remove(path: *const c_char) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<TruncateTerminalFn>::symbol(c"truncate") }), fallback = -1)]
    #[infix(Vfs::truncate)]
    pub(crate) unsafe extern "C" fn truncate(path: *const c_char, length: off_t) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<ReadlinkTerminalFn>::symbol(c"readlink") }), fallback = -1)]
    #[infix(Vfs::readlink)]
    pub(crate) unsafe extern "C" fn readlink(path: *const c_char, out: *mut c_char, size: usize) -> isize;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<ReadlinkatTerminalFn>::symbol(c"readlinkat") }), fallback = -1)]
    #[infix(Vfs::readlinkat)]
    pub(crate) unsafe extern "C" fn readlinkat(directory: c_int, path: *const c_char, out: *mut c_char, size: usize) -> isize;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<UtimensatTerminalFn>::symbol(c"utimensat") }), fallback = -1)]
    #[infix(Vfs::utimensat)]
    pub(crate) unsafe extern "C" fn utimensat(directory: c_int, path: *const c_char, times: *const timespec, flags: c_int) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<UtimesTerminalFn>::symbol(c"utimes") }), fallback = -1)]
    #[infix(Vfs::utimes)]
    pub(crate) unsafe extern "C" fn utimes(path: *const c_char, times: *const timeval) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<ChdirTerminalFn>::symbol(c"chdir") }), fallback = -1)]
    #[infix(Vfs::chdir)]
    pub(crate) unsafe extern "C" fn chdir(path: *const c_char) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<StatfsTerminalFn>::symbol(c"statfs") }), fallback = -1)]
    #[infix(Vfs::statfs)]
    pub(crate) unsafe extern "C" fn statfs(path: *const c_char, out: *mut libc::statfs) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<StatvfsTerminalFn>::symbol(c"statvfs") }), fallback = -1)]
    #[infix(Vfs::statvfs)]
    pub(crate) unsafe extern "C" fn statvfs(path: *const c_char, out: *mut libc::statvfs) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<Statvfs64TerminalFn>::symbol(c"statvfs64") }), fallback = -1)]
    #[infix(Vfs::statvfs64)]
    pub(crate) unsafe extern "C" fn statvfs64(path: *const c_char, out: *mut libc::statvfs) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<ChmodTerminalFn>::symbol(c"chmod") }), fallback = -1)]
    #[infix(Vfs::chmod)]
    pub(crate) unsafe extern "C" fn chmod(path: *const c_char, mode: mode_t) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<FchmodatTerminalFn>::symbol(c"fchmodat") }), fallback = -1)]
    #[infix(Vfs::fchmodat)]
    pub(crate) unsafe extern "C" fn fchmodat(directory: c_int, path: *const c_char, mode: mode_t, flags: c_int) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<ChownTerminalFn>::symbol(c"chown") }), fallback = -1)]
    #[infix(Vfs::chown)]
    pub(crate) unsafe extern "C" fn chown(path: *const c_char, owner: uid_t, group: gid_t) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<LchownTerminalFn>::symbol(c"lchown") }), fallback = -1)]
    #[infix(Vfs::lchown)]
    pub(crate) unsafe extern "C" fn lchown(path: *const c_char, owner: uid_t, group: gid_t) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<FchownatTerminalFn>::symbol(c"fchownat") }), fallback = -1)]
    #[infix(Vfs::fchownat)]
    pub(crate) unsafe extern "C" fn fchownat(directory: c_int, path: *const c_char, owner: uid_t, group: gid_t, flags: c_int) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<CloseTerminalFn>::symbol(c"close") }), fallback = -1)]
    #[infix(Vfs::close)]
    pub(crate) unsafe extern "C" fn close(descriptor: c_int) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<FdopendirTerminalFn>::symbol(c"fdopendir") }), fallback = std::ptr::null_mut())]
    #[infix(Vfs::fdopendir)]
    pub(crate) unsafe extern "C" fn fdopendir(descriptor: c_int) -> *mut DIR;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<OpendirTerminalFn>::symbol(c"opendir") }), fallback = std::ptr::null_mut())]
    #[infix(Vfs::opendir)]
    pub(crate) unsafe extern "C" fn opendir(path: *const c_char) -> *mut DIR;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<ScandirTerminalFn>::symbol(c"scandir") }), fallback = -1)]
    #[infix(Vfs::scandir)]
    pub(crate) unsafe extern "C" fn scandir(path: *const c_char, list: *mut *mut *mut dirent, filter: *const c_void, compare: *const c_void) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<RealpathTerminalFn>::symbol(c"realpath") }), fallback = std::ptr::null_mut())]
    #[infix(Vfs::realpath)]
    pub(crate) unsafe extern "C" fn realpath(path: *const c_char, resolved: *mut c_char) -> *mut c_char;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<RenameTerminalFn>::symbol(c"rename") }), fallback = -1)]
    #[infix(Vfs::rename)]
    pub(crate) unsafe extern "C" fn rename(from: *const c_char, to: *const c_char) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<RenameatTerminalFn>::symbol(c"renameat") }), fallback = -1)]
    #[infix(Vfs::renameat)]
    pub(crate) unsafe extern "C" fn renameat(from_directory: c_int, from: *const c_char, to_directory: c_int, to: *const c_char) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<Renameat2TerminalFn>::symbol(c"renameat2") }), fallback = -1)]
    #[infix(Vfs::renameat2)]
    pub(crate) unsafe extern "C" fn renameat2(from_directory: c_int, from: *const c_char, to_directory: c_int, to: *const c_char, flags: c_uint) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<LinkTerminalFn>::symbol(c"link") }), fallback = -1)]
    #[infix(Vfs::link)]
    pub(crate) unsafe extern "C" fn link(from: *const c_char, to: *const c_char) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<LinkatTerminalFn>::symbol(c"linkat") }), fallback = -1)]
    #[infix(Vfs::linkat)]
    pub(crate) unsafe extern "C" fn linkat(from_directory: c_int, from: *const c_char, to_directory: c_int, to: *const c_char, flags: c_int) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<SymlinkTerminalFn>::symbol(c"symlink") }), fallback = -1)]
    #[infix(Vfs::symlink)]
    pub(crate) unsafe extern "C" fn symlink(target: *const c_char, path: *const c_char) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<SymlinkatTerminalFn>::symbol(c"symlinkat") }), fallback = -1)]
    #[infix(Vfs::symlinkat)]
    pub(crate) unsafe extern "C" fn symlinkat(target: *const c_char, directory: c_int, path: *const c_char) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<ReaddirTerminalFn>::symbol(c"readdir") }), fallback = std::ptr::null_mut())]
    #[infix(Vfs::readdir)]
    pub(crate) unsafe extern "C" fn readdir(directory: *mut DIR) -> *mut dirent;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<Readdir64TerminalFn>::symbol(c"readdir64") }), fallback = std::ptr::null_mut())]
    #[infix(Vfs::readdir64)]
    pub(crate) unsafe extern "C" fn readdir64(directory: *mut DIR) -> *mut dirent;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<ClosedirTerminalFn>::symbol(c"closedir") }), fallback = -1)]
    #[infix(Vfs::closedir)]
    pub(crate) unsafe extern "C" fn closedir(directory: *mut DIR) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<RewinddirTerminalFn>::symbol(c"rewinddir") }), fallback = ())]
    #[infix(Vfs::rewinddir)]
    pub(crate) unsafe extern "C" fn rewinddir(directory: *mut DIR);

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<TelldirTerminalFn>::symbol(c"telldir") }), fallback = -1)]
    #[infix(Vfs::telldir)]
    pub(crate) unsafe extern "C" fn telldir(directory: *mut DIR) -> c_long;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<SeekdirTerminalFn>::symbol(c"seekdir") }), fallback = ())]
    #[infix(Vfs::seekdir)]
    pub(crate) unsafe extern "C" fn seekdir(directory: *mut DIR, position: c_long);

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<DirfdTerminalFn>::symbol(c"dirfd") }), fallback = -1)]
    #[infix(Vfs::dirfd)]
    pub(crate) unsafe extern "C" fn dirfd(directory: *mut DIR) -> c_int;
}

impl Remote {
    const DEVICE: u64 = 0x706f_6c79;

    fn call(request: &Request) -> Result<(Response, Option<OwnedFd>), Errno> {
        let vfs = VFS.get().expect("remote paths need a configured filesystem");
        let frame = Frame::encode(request).map_err(|_| Errno::INVAL)?;
        let (reply, descriptor) = CLIENT.with_borrow_mut(|client| {
            if client.is_none() {
                *client = Some(UnixClient::connect(&vfs.socket).map_err(|error| Self::errno(&error))?);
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

    fn units(path: &str) -> Vec<u8> {
        path.as_bytes().to_vec()
    }

    fn stat(path: &str) -> Result<Attributes, Errno> {
        match Self::call(&Request::Stat { path: Self::units(path) })? {
            (Response::Attributes(attributes), _) => Ok(attributes),
            _ => Err(Errno::IO),
        }
    }

    fn change(request: &Request) -> Result<(), Errno> {
        match Self::call(request)? {
            (Response::Changed(_) | Response::Attributes(_) | Response::Done, _) => Ok(()),
            _ => Err(Errno::IO),
        }
    }

    /// Stands in for the VFS directory at `path` where a descriptor is needed: the endpoint
    /// root is a real, empty directory, and `*at` calls resolve against `path`.
    fn directory_descriptor(path: &str, flags: c_int) -> Result<c_int, Errno> {
        let root = Vfs::endpoint_root();
        match unsafe { libc::open(root.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | (flags & libc::O_CLOEXEC)) } {
            -1 => Err(Errno::from_raw_os_error(unsafe { *libc::__errno() })),
            descriptor => {
                DIRECTORIES.insert(descriptor, path.to_owned());
                Ok(descriptor)
            }
        }
    }

    fn open(path: &str, flags: c_int) -> Result<c_int, Errno> {
        let access = flags & libc::O_ACCMODE;
        let (read, write) = (access != libc::O_WRONLY, access != libc::O_RDONLY);
        match Self::stat(path) {
            Ok(_) if flags & libc::O_CREAT != 0 && flags & libc::O_EXCL != 0 => return Err(Errno::EXIST),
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
        let descriptor = descriptor.into_raw_fd();
        let status = flags & (libc::O_APPEND | libc::O_NONBLOCK);
        if status != 0 {
            unsafe { libc::fcntl(descriptor, libc::F_SETFL, status) };
        }
        if flags & libc::O_CLOEXEC == 0 {
            unsafe { libc::fcntl(descriptor, libc::F_SETFD, 0) };
        }
        Ok(descriptor)
    }

    fn inode(path: &str) -> u64 {
        path.bytes()
            .fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
    }

    fn mode(attributes: &Attributes) -> u32 {
        let kind = match attributes.kind {
            ItemKind::File => libc::S_IFREG,
            ItemKind::Directory => libc::S_IFDIR,
            ItemKind::Symlink => libc::S_IFLNK,
        };
        kind | (attributes.mode & 0o7777)
    }

    fn fill_stat(path: &str, attributes: &Attributes, out: *mut libc::stat) {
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

    fn fill_statx(path: &str, attributes: &Attributes, out: *mut libc::statx) {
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

    fn list(path: &str) -> Result<Vec<dirent>, Errno> {
        let (Response::Entries(entries), _) = Self::call(&Request::List { path: Self::units(path) })? else {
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
            listing.push(Self::entry(&entry.name, entry.attributes.kind, Self::inode(&child), listing.len() + 1));
        }
        Ok(listing)
    }

    fn remove(path: &str, directory: bool) -> Result<(), Errno> {
        Self::change(&Request::Remove {
            path: Self::units(path),
            directory,
        })
    }

    fn rename(from: &str, to: &str) -> Result<(), Errno> {
        Self::change(&Request::Rename {
            source: Self::units(from),
            target: Self::units(to),
            replace: true,
        })
    }
}

impl Vfs {
    pub(crate) fn configure(identities: Vec<(String, String)>, excluded: Vec<String>, endpoint: String, socket: String) {
        let vfs = Self {
            identities,
            excluded,
            endpoint,
            socket: PathBuf::from(socket),
        };
        if VFS.set(vfs).is_err() {
            Logcat::info("filesystem is already configured");
            return;
        }
        if let Err(error) = VfsInstallation::install() {
            Logcat::info(&format!("filesystem hooks failed to install: {error:?}"));
        }
    }

    fn under<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
        path.strip_prefix(prefix).filter(|tail| tail.is_empty() || tail.starts_with('/'))
    }

    fn remote(&self, path: &str) -> Option<String> {
        Self::under(path, &self.endpoint).map(|rest| match rest {
            "" => "/".to_owned(),
            rest => rest.to_owned(),
        })
    }

    fn endpoint_root() -> CString {
        let vfs = VFS.get().expect("remote paths need a configured filesystem");
        CString::new(vfs.endpoint.as_str()).expect("paths hold no NUL")
    }

    fn route(path: *const c_char) -> Route {
        let unchanged = Route::Local(Path {
            original: path,
            mapped: None,
        });
        if path.is_null() {
            return unchanged;
        }
        let (Some(vfs), Ok(text)) = (VFS.get(), unsafe { CStr::from_ptr(path) }.to_str()) else {
            return unchanged;
        };
        if let Some(rest) = vfs.remote(text) {
            return Route::Remote(rest);
        }
        for (from, to) in &vfs.identities {
            let Some(tail) = Self::under(text, from) else {
                continue;
            };
            if vfs.excluded.iter().any(|excluded| Self::under(tail, excluded).is_some()) {
                break;
            }
            let mapped = format!("{to}{tail}");
            if let Some(rest) = vfs.remote(&mapped) {
                return Route::Remote(rest);
            }
            return Route::Local(Path {
                original: path,
                mapped: Some(CString::new(mapped).expect("paths hold no NUL")),
            });
        }
        unchanged
    }

    /// Routes `path` as an `*at` call resolves it against `directory`: a relative or empty path
    /// against a VFS directory's descriptor names a remote path under it.
    fn route_at(directory: c_int, path: *const c_char) -> Route {
        if !path.is_null()
            && unsafe { *path } != b'/' as c_char
            && let Some(parent) = DIRECTORIES.get(&directory)
            && let Ok(text) = unsafe { CStr::from_ptr(path) }.to_str()
        {
            let joined = Self::normal(format!("{}/{text}", *parent).as_bytes());
            return Route::Remote(joined.into_string().expect("joined from UTF-8 paths"));
        }
        Self::route(path)
    }

    fn fail<T>(error: Errno, result: T) -> T {
        unsafe { *libc::__errno() = error.raw_os_error() };
        result
    }

    fn status(result: Result<(), Errno>) -> c_int {
        result.map_or_else(|error| Self::fail(error, -1), |()| 0)
    }

    fn descriptor(result: Result<c_int, Errno>) -> c_int {
        result.unwrap_or_else(|error| Self::fail(error, -1))
    }

    fn existing(rest: &str) -> c_int {
        Self::status(Remote::stat(rest).map(drop))
    }

    fn local(route: Route) -> Result<Path, Errno> {
        match route {
            Route::Local(path) => Ok(path),
            Route::Remote(_) => Err(Errno::NOTSUP),
        }
    }

    fn stream_flags(mode: &CStr) -> c_int {
        let mode = mode.to_bytes();
        let mut flags = match (mode.contains(&b'+'), mode.first()) {
            (true, _) => libc::O_RDWR,
            (false, Some(b'r')) => libc::O_RDONLY,
            _ => libc::O_WRONLY,
        };
        match mode.first() {
            Some(b'w') => flags |= libc::O_CREAT | libc::O_TRUNC,
            Some(b'a') => flags |= libc::O_CREAT | libc::O_APPEND,
            _ => {}
        }
        if mode.contains(&b'e') {
            flags |= libc::O_CLOEXEC;
        }
        if mode.contains(&b'x') {
            flags |= libc::O_EXCL;
        }
        flags
    }

    fn stat_remote(rest: &str, out: *mut libc::stat) -> c_int {
        match Remote::stat(rest) {
            Ok(attributes) => {
                Remote::fill_stat(rest, &attributes, out);
                0
            }
            Err(error) => Self::fail(error, -1),
        }
    }

    fn create_directory(rest: &str) -> c_int {
        Self::status(Remote::change(&Request::Create {
            path: Remote::units(rest),
            directory: true,
            size: None,
            readonly: None,
        }))
    }

    fn set_readonly(rest: &str, mode: mode_t) -> c_int {
        Self::status(Remote::change(&Request::SetAttributes {
            path: Remote::units(rest),
            size: None,
            readonly: Some(mode & 0o222 == 0),
        }))
    }

    fn read_link(rest: &str, out: *mut c_char, size: usize) -> isize {
        match Remote::call(&Request::ReadLink { path: Remote::units(rest) }) {
            Ok((Response::Link(target), _)) => {
                let length = target.len().min(size);
                unsafe { std::ptr::copy_nonoverlapping(target.as_ptr().cast(), out, length) };
                length as isize
            }
            Ok(_) => Self::fail(Errno::IO, -1),
            Err(error) => Self::fail(error, -1),
        }
    }

    /// Runs `body` on `directory` when it is a VFS listing.
    fn listing<T>(directory: *mut DIR, body: impl FnOnce(&mut Listing) -> T) -> Option<T> {
        LISTINGS.get_mut(&(directory as usize)).map(|mut listing| body(&mut listing))
    }

    /// Lists the VFS directory at `rest` as a `DIR`, whose descriptor is `descriptor` or a new one.
    fn open_listing(rest: &str, descriptor: Option<c_int>) -> *mut DIR {
        let listing = Remote::list(rest).and_then(|entries| {
            Ok(Listing {
                entries,
                position: 0,
                descriptor: descriptor.map_or_else(|| Remote::directory_descriptor(rest, libc::O_CLOEXEC), Ok)?,
            })
        });
        match listing {
            Ok(listing) => {
                let listing = Box::new(listing);
                let directory = std::ptr::from_ref::<Listing>(&listing).cast_mut().cast::<DIR>();
                LISTINGS.insert(directory as usize, listing);
                directory
            }
            Err(error) => Self::fail(error, std::ptr::null_mut()),
        }
    }

    fn scan(
        rest: &str,
        list: *mut *mut *mut dirent,
        filter: Option<unsafe extern "C" fn(*const dirent) -> c_int>,
        compare: Option<unsafe extern "C" fn(*const c_void, *const c_void) -> c_int>,
    ) -> c_int {
        let entries = match Remote::list(rest) {
            Ok(entries) => entries,
            Err(error) => return Self::fail(error, -1),
        };
        let mut selected = Vec::new();
        let release = |selected: &[*mut dirent]| selected.iter().for_each(|entry| unsafe { libc::free(entry.cast()) });
        for entry in entries {
            if filter.is_some_and(|filter| unsafe { filter(&entry) } == 0) {
                continue;
            }
            let copy = unsafe { libc::malloc(std::mem::size_of::<dirent>()) }.cast::<dirent>();
            if copy.is_null() {
                release(&selected);
                return Self::fail(Errno::NOMEM, -1);
            }
            unsafe { copy.write(entry) };
            selected.push(copy);
        }
        let size = std::mem::size_of::<*mut dirent>();
        let array = unsafe { libc::malloc(size * selected.len().max(1)) }.cast::<*mut dirent>();
        if array.is_null() {
            release(&selected);
            return Self::fail(Errno::NOMEM, -1);
        }
        unsafe { std::ptr::copy_nonoverlapping(selected.as_ptr(), array, selected.len()) };
        if let Some(compare) = compare {
            unsafe { libc::qsort(array.cast(), selected.len(), size, Some(compare)) };
        }
        unsafe { list.write(array) };
        selected.len() as c_int
    }

    /// The absolute `path` with `.`, `..` and repeated separators resolved, as `realpath` gives it.
    fn normal(path: &[u8]) -> CString {
        let mut parts = Vec::new();
        for part in path.split(|byte| *byte == b'/') {
            match part {
                b"" | b"." => {}
                b".." => {
                    parts.pop();
                }
                part => parts.push(part),
            }
        }
        let text = if parts.is_empty() { b"/".to_vec() } else { parts.iter().flat_map(|part| [&b"/"[..], part].concat()).collect() };
        CString::new(text).expect("paths hold no NUL")
    }

    fn rename_routes(from: Route, to: Route) -> Result<(Path, Path), c_int> {
        match (from, to) {
            (Route::Local(from), Route::Local(to)) => Ok((from, to)),
            (Route::Remote(from), Route::Remote(to)) => Err(Self::status(Remote::rename(&from, &to))),
            _ => Err(Self::fail(Errno::XDEV, -1)),
        }
    }

    unsafe fn open(path: *const c_char, flags: c_int, mode: mode_t, mut next: OpenContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::descriptor(Remote::open(&rest, flags)),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), flags, mode),
        }
    }

    unsafe fn open_2(path: *const c_char, flags: c_int, mut next: Open2Context<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::descriptor(Remote::open(&rest, flags)),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), flags),
        }
    }

    unsafe fn openat(directory: c_int, path: *const c_char, flags: c_int, mode: mode_t, mut next: OpenatContext<'_>) -> c_int {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => Self::descriptor(Remote::open(&rest, flags)),
            Route::Local(path) => polymer_hook::next!(next, directory, path.as_ptr(), flags, mode),
        }
    }

    unsafe fn openat_2(directory: c_int, path: *const c_char, flags: c_int, mut next: Openat2Context<'_>) -> c_int {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => Self::descriptor(Remote::open(&rest, flags)),
            Route::Local(path) => polymer_hook::next!(next, directory, path.as_ptr(), flags),
        }
    }

    unsafe fn creat(path: *const c_char, mode: mode_t, mut next: CreatContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::descriptor(Remote::open(&rest, libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC)),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), mode),
        }
    }

    unsafe fn fopen(path: *const c_char, mode: *const c_char, mut next: FopenContext<'_>) -> *mut FILE {
        match Self::route(path) {
            Route::Remote(rest) => match Remote::open(&rest, Self::stream_flags(unsafe { CStr::from_ptr(mode) })) {
                Ok(descriptor) => unsafe { libc::fdopen(descriptor, mode) },
                Err(error) => Self::fail(error, std::ptr::null_mut()),
            },
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), mode),
        }
    }

    unsafe fn freopen(path: *const c_char, mode: *const c_char, stream: *mut FILE, mut next: FreopenContext<'_>) -> *mut FILE {
        match Self::route(path) {
            Route::Remote(_) => Self::fail(Errno::NOTSUP, std::ptr::null_mut()),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), mode, stream),
        }
    }

    unsafe fn stat(path: *const c_char, out: *mut libc::stat, mut next: StatContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::stat_remote(&rest, out),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), out),
        }
    }

    unsafe fn lstat(path: *const c_char, out: *mut libc::stat, mut next: LstatContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::stat_remote(&rest, out),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), out),
        }
    }

    unsafe fn stat64(path: *const c_char, out: *mut libc::stat, mut next: Stat64Context<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::stat_remote(&rest, out),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), out),
        }
    }

    unsafe fn lstat64(path: *const c_char, out: *mut libc::stat, mut next: Lstat64Context<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::stat_remote(&rest, out),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), out),
        }
    }

    unsafe fn fstatat(directory: c_int, path: *const c_char, out: *mut libc::stat, flags: c_int, mut next: FstatatContext<'_>) -> c_int {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => Self::stat_remote(&rest, out),
            Route::Local(path) => polymer_hook::next!(next, directory, path.as_ptr(), out, flags),
        }
    }

    unsafe fn statx(directory: c_int, path: *const c_char, flags: c_int, mask: c_uint, out: *mut c_void, mut next: StatxContext<'_>) -> c_int {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => match Remote::stat(&rest) {
                Ok(attributes) => {
                    Remote::fill_statx(&rest, &attributes, out.cast());
                    0
                }
                Err(error) => Self::fail(error, -1),
            },
            Route::Local(path) => polymer_hook::next!(next, directory, path.as_ptr(), flags, mask, out),
        }
    }

    unsafe fn access(path: *const c_char, mode: c_int, mut next: AccessContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::existing(&rest),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), mode),
        }
    }

    unsafe fn faccessat(directory: c_int, path: *const c_char, mode: c_int, flags: c_int, mut next: FaccessatContext<'_>) -> c_int {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => Self::existing(&rest),
            Route::Local(path) => polymer_hook::next!(next, directory, path.as_ptr(), mode, flags),
        }
    }

    /// Creates a uniquely named file from `template`, whose last six characters are `XXXXXX`, and writes the
    /// chosen name back into it.
    unsafe fn mkstemp(template: *mut c_char, mut next: MkstempContext<'_>) -> c_int {
        let Route::Remote(rest) = Self::route(template) else {
            return polymer_hook::next!(next, template);
        };
        let Some(stem) = rest.strip_suffix("XXXXXX") else {
            return Self::fail(Errno::INVAL, -1);
        };
        let suffix_at = unsafe { libc::strlen(template) } - 6;
        loop {
            let suffix = format!("{:06x}", unsafe { libc::arc4random() } & 0xff_ffff);
            match Remote::open(&format!("{stem}{suffix}"), libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_CLOEXEC) {
                Err(Errno::EXIST) => continue,
                Err(error) => return Self::fail(error, -1),
                Ok(descriptor) => {
                    unsafe { std::ptr::copy_nonoverlapping(suffix.as_ptr().cast(), template.add(suffix_at), 6) };
                    return descriptor;
                }
            }
        }
    }

    unsafe fn mkdir(path: *const c_char, mode: mode_t, mut next: MkdirContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::create_directory(&rest),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), mode),
        }
    }

    unsafe fn mkdirat(directory: c_int, path: *const c_char, mode: mode_t, mut next: MkdiratContext<'_>) -> c_int {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => Self::create_directory(&rest),
            Route::Local(path) => polymer_hook::next!(next, directory, path.as_ptr(), mode),
        }
    }

    unsafe fn unlink(path: *const c_char, mut next: UnlinkContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::status(Remote::remove(&rest, false)),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr()),
        }
    }

    unsafe fn unlinkat(directory: c_int, path: *const c_char, flags: c_int, mut next: UnlinkatContext<'_>) -> c_int {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => Self::status(Remote::remove(&rest, flags & libc::AT_REMOVEDIR != 0)),
            Route::Local(path) => polymer_hook::next!(next, directory, path.as_ptr(), flags),
        }
    }

    unsafe fn rmdir(path: *const c_char, mut next: RmdirContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::status(Remote::remove(&rest, true)),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr()),
        }
    }

    unsafe fn remove(path: *const c_char, mut next: RemoveContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::status(
                Remote::stat(&rest).and_then(|attributes| Remote::remove(&rest, attributes.kind == ItemKind::Directory)),
            ),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr()),
        }
    }

    unsafe fn truncate(path: *const c_char, length: off_t, mut next: TruncateContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::status(Remote::change(&Request::SetAttributes {
                path: Remote::units(&rest),
                size: Some(length as u64),
                readonly: None,
            })),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), length),
        }
    }

    unsafe fn readlink(path: *const c_char, out: *mut c_char, size: usize, mut next: ReadlinkContext<'_>) -> isize {
        match Self::route(path) {
            Route::Remote(rest) => Self::read_link(&rest, out, size),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), out, size),
        }
    }

    unsafe fn readlinkat(directory: c_int, path: *const c_char, out: *mut c_char, size: usize, mut next: ReadlinkatContext<'_>) -> isize {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => Self::read_link(&rest, out, size),
            Route::Local(path) => polymer_hook::next!(next, directory, path.as_ptr(), out, size),
        }
    }

    unsafe fn utimensat(directory: c_int, path: *const c_char, times: *const timespec, flags: c_int, mut next: UtimensatContext<'_>) -> c_int {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => Self::existing(&rest),
            Route::Local(path) => polymer_hook::next!(next, directory, path.as_ptr(), times, flags),
        }
    }

    unsafe fn utimes(path: *const c_char, times: *const timeval, mut next: UtimesContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::existing(&rest),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), times),
        }
    }

    unsafe fn chdir(path: *const c_char, mut next: ChdirContext<'_>) -> c_int {
        match Self::local(Self::route(path)) {
            Ok(path) => polymer_hook::next!(next, path.as_ptr()),
            Err(error) => Self::fail(error, -1),
        }
    }

    unsafe fn statfs(path: *const c_char, out: *mut libc::statfs, mut next: StatfsContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(_) => polymer_hook::next!(next, Self::endpoint_root().as_ptr(), out),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), out),
        }
    }

    unsafe fn statvfs(path: *const c_char, out: *mut libc::statvfs, mut next: StatvfsContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(_) => polymer_hook::next!(next, Self::endpoint_root().as_ptr(), out),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), out),
        }
    }

    unsafe fn statvfs64(path: *const c_char, out: *mut libc::statvfs, mut next: Statvfs64Context<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(_) => polymer_hook::next!(next, Self::endpoint_root().as_ptr(), out),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), out),
        }
    }

    unsafe fn chmod(path: *const c_char, mode: mode_t, mut next: ChmodContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::set_readonly(&rest, mode),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), mode),
        }
    }

    unsafe fn fchmodat(directory: c_int, path: *const c_char, mode: mode_t, flags: c_int, mut next: FchmodatContext<'_>) -> c_int {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => Self::set_readonly(&rest, mode),
            Route::Local(path) => polymer_hook::next!(next, directory, path.as_ptr(), mode, flags),
        }
    }

    unsafe fn chown(path: *const c_char, owner: uid_t, group: gid_t, mut next: ChownContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::existing(&rest),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), owner, group),
        }
    }

    unsafe fn lchown(path: *const c_char, owner: uid_t, group: gid_t, mut next: LchownContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::existing(&rest),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), owner, group),
        }
    }

    unsafe fn fchownat(directory: c_int, path: *const c_char, owner: uid_t, group: gid_t, flags: c_int, mut next: FchownatContext<'_>) -> c_int {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => Self::existing(&rest),
            Route::Local(path) => polymer_hook::next!(next, directory, path.as_ptr(), owner, group, flags),
        }
    }

    unsafe fn opendir(path: *const c_char, mut next: OpendirContext<'_>) -> *mut DIR {
        match Self::route(path) {
            Route::Remote(rest) => Self::open_listing(&rest, None),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr()),
        }
    }

    unsafe fn readdir(directory: *mut DIR, mut next: ReaddirContext<'_>) -> *mut dirent {
        match Self::advance(directory) {
            Some(entry) => entry,
            None => polymer_hook::next!(next, directory),
        }
    }

    unsafe fn readdir64(directory: *mut DIR, mut next: Readdir64Context<'_>) -> *mut dirent {
        match Self::advance(directory) {
            Some(entry) => entry,
            None => polymer_hook::next!(next, directory),
        }
    }

    /// The next entry of `directory` when it is a VFS listing, null at its end; `None` for any other stream.
    fn advance(directory: *mut DIR) -> Option<*mut dirent> {
        Self::listing(directory, |listing| match listing.entries.get_mut(listing.position) {
            Some(entry) => {
                listing.position += 1;
                std::ptr::from_mut(entry)
            }
            None => std::ptr::null_mut(),
        })
    }

    unsafe fn close(descriptor: c_int, mut next: CloseContext<'_>) -> c_int {
        DIRECTORIES.remove(&descriptor);
        polymer_hook::next!(next, descriptor)
    }

    unsafe fn fdopendir(descriptor: c_int, mut next: FdopendirContext<'_>) -> *mut DIR {
        match DIRECTORIES.get(&descriptor).map(|path| path.clone()) {
            Some(rest) => Self::open_listing(&rest, Some(descriptor)),
            None => polymer_hook::next!(next, descriptor),
        }
    }

    unsafe fn closedir(directory: *mut DIR, mut next: ClosedirContext<'_>) -> c_int {
        match LISTINGS.remove(&(directory as usize)) {
            Some((_, listing)) => {
                DIRECTORIES.remove(&listing.descriptor);
                unsafe { libc::close(listing.descriptor) };
                0
            }
            None => polymer_hook::next!(next, directory),
        }
    }

    unsafe fn rewinddir(directory: *mut DIR, mut next: RewinddirContext<'_>) {
        if Self::listing(directory, |listing| listing.position = 0).is_none() {
            polymer_hook::next!(next, directory);
        }
    }

    unsafe fn telldir(directory: *mut DIR, mut next: TelldirContext<'_>) -> c_long {
        match Self::listing(directory, |listing| listing.position as c_long) {
            Some(position) => position,
            None => polymer_hook::next!(next, directory),
        }
    }

    unsafe fn seekdir(directory: *mut DIR, position: c_long, mut next: SeekdirContext<'_>) {
        let sought = Self::listing(directory, |listing| listing.position = (position.max(0) as usize).min(listing.entries.len()));
        if sought.is_none() {
            polymer_hook::next!(next, directory, position);
        }
    }

    unsafe fn dirfd(directory: *mut DIR, mut next: DirfdContext<'_>) -> c_int {
        match Self::listing(directory, |listing| listing.descriptor) {
            Some(descriptor) => descriptor,
            None => polymer_hook::next!(next, directory),
        }
    }

    unsafe fn scandir(
        path: *const c_char,
        list: *mut *mut *mut dirent,
        filter: *const c_void,
        compare: *const c_void,
        mut next: ScandirContext<'_>,
    ) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => {
                let (filter, compare) = unsafe { (std::mem::transmute(filter), std::mem::transmute(compare)) };
                Self::scan(&rest, list, filter, compare)
            }
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), list, filter, compare),
        }
    }

    unsafe fn realpath(path: *const c_char, resolved: *mut c_char, mut next: RealpathContext<'_>) -> *mut c_char {
        if let Route::Local(path) = Self::route(path) {
            return polymer_hook::next!(next, path.as_ptr(), resolved);
        }
        let normal = Self::normal(unsafe { CStr::from_ptr(path) }.to_bytes());
        let rest = match Self::route(normal.as_ptr()) {
            Route::Remote(rest) => rest,
            Route::Local(path) => return polymer_hook::next!(next, path.as_ptr(), resolved),
        };
        if normal.as_bytes_with_nul().len() > libc::PATH_MAX as usize {
            return Self::fail(Errno::NAMETOOLONG, std::ptr::null_mut());
        }
        match Remote::stat(&rest) {
            Ok(_) if resolved.is_null() => unsafe { libc::strdup(normal.as_ptr()) },
            Ok(_) => {
                unsafe { libc::strcpy(resolved, normal.as_ptr()) };
                resolved
            }
            Err(error) => Self::fail(error, std::ptr::null_mut()),
        }
    }

    unsafe fn rename(from: *const c_char, to: *const c_char, mut next: RenameContext<'_>) -> c_int {
        match Self::rename_routes(Self::route(from), Self::route(to)) {
            Ok((from, to)) => polymer_hook::next!(next, from.as_ptr(), to.as_ptr()),
            Err(result) => result,
        }
    }

    unsafe fn renameat(from_directory: c_int, from: *const c_char, to_directory: c_int, to: *const c_char, mut next: RenameatContext<'_>) -> c_int {
        match Self::rename_routes(Self::route_at(from_directory, from), Self::route_at(to_directory, to)) {
            Ok((from, to)) => polymer_hook::next!(next, from_directory, from.as_ptr(), to_directory, to.as_ptr()),
            Err(result) => result,
        }
    }

    unsafe fn renameat2(
        from_directory: c_int,
        from: *const c_char,
        to_directory: c_int,
        to: *const c_char,
        flags: c_uint,
        mut next: Renameat2Context<'_>,
    ) -> c_int {
        match Self::rename_routes(Self::route_at(from_directory, from), Self::route_at(to_directory, to)) {
            Ok((from, to)) => polymer_hook::next!(next, from_directory, from.as_ptr(), to_directory, to.as_ptr(), flags),
            Err(result) => result,
        }
    }

    unsafe fn link(from: *const c_char, to: *const c_char, mut next: LinkContext<'_>) -> c_int {
        match (Self::local(Self::route(from)), Self::local(Self::route(to))) {
            (Ok(from), Ok(to)) => polymer_hook::next!(next, from.as_ptr(), to.as_ptr()),
            (Err(error), _) | (_, Err(error)) => Self::fail(error, -1),
        }
    }

    unsafe fn linkat(
        from_directory: c_int,
        from: *const c_char,
        to_directory: c_int,
        to: *const c_char,
        flags: c_int,
        mut next: LinkatContext<'_>,
    ) -> c_int {
        match (Self::local(Self::route_at(from_directory, from)), Self::local(Self::route_at(to_directory, to))) {
            (Ok(from), Ok(to)) => polymer_hook::next!(next, from_directory, from.as_ptr(), to_directory, to.as_ptr(), flags),
            (Err(error), _) | (_, Err(error)) => Self::fail(error, -1),
        }
    }

    unsafe fn symlink(target: *const c_char, path: *const c_char, mut next: SymlinkContext<'_>) -> c_int {
        match Self::local(Self::route(path)) {
            Ok(path) => polymer_hook::next!(next, target, path.as_ptr()),
            Err(error) => Self::fail(error, -1),
        }
    }

    unsafe fn symlinkat(target: *const c_char, directory: c_int, path: *const c_char, mut next: SymlinkatContext<'_>) -> c_int {
        match Self::local(Self::route_at(directory, path)) {
            Ok(path) => polymer_hook::next!(next, target, directory, path.as_ptr()),
            Err(error) => Self::fail(error, -1),
        }
    }
}
