use super::{DIRECTORIES, OPENED, Route, Vfs, listing::LISTINGS, remote::Remote};
use libc::{
    DIR, FILE, c_char, c_int, c_long, c_uint, dirent, gid_t, mode_t, off_t, timespec, timeval,
    uid_t,
};
use polymer_hook::android::ImportDetour;
use polymer_vfs_server::wire::ItemKind;
use rustix::io::Errno;
use std::ffi::{CStr, c_void};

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
    #[terminal(installed(target = unsafe { ImportDetour::<FstatTerminalFn>::symbol(c"fstat") }), fallback = -1)]
    #[infix(Vfs::fstat)]
    pub(crate) unsafe extern "C" fn fstat(descriptor: c_int, out: *mut libc::stat) -> c_int;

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
    #[terminal(installed(target = unsafe { ImportDetour::<FtruncateTerminalFn>::symbol(c"ftruncate") }), fallback = -1)]
    #[infix(Vfs::ftruncate)]
    pub(crate) unsafe extern "C" fn ftruncate(descriptor: c_int, length: off_t) -> c_int;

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
    #[terminal(installed(target = unsafe { ImportDetour::<DupTerminalFn>::symbol(c"dup") }), fallback = -1)]
    #[infix(Vfs::dup)]
    pub(crate) unsafe extern "C" fn dup(descriptor: c_int) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<Dup2TerminalFn>::symbol(c"dup2") }), fallback = -1)]
    #[infix(Vfs::dup2)]
    pub(crate) unsafe extern "C" fn dup2(descriptor: c_int, copy: c_int) -> c_int;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<Dup3TerminalFn>::symbol(c"dup3") }), fallback = -1)]
    #[infix(Vfs::dup3)]
    pub(crate) unsafe extern "C" fn dup3(descriptor: c_int, copy: c_int, flags: c_int) -> c_int;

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
    #[terminal(installed(target = unsafe { ImportDetour::<SyscallTerminalFn>::symbol(c"syscall") }), fallback = -1)]
    #[infix(Vfs::syscall)]
    pub(crate) unsafe extern "C" fn syscall(number: c_long, a: usize, b: usize, c: usize, d: usize, e: usize, f: usize) -> c_long;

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

impl Vfs {
    unsafe fn open(
        path: *const c_char,
        flags: c_int,
        mode: mode_t,
        mut next: OpenContext<'_>,
    ) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::descriptor(Remote::open(&rest, flags)),
            Route::Local(path) => {
                Self::opened(polymer_hook::next!(next, path.as_ptr(), flags, mode))
            }
        }
    }

    unsafe fn open_2(path: *const c_char, flags: c_int, mut next: Open2Context<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::descriptor(Remote::open(&rest, flags)),
            Route::Local(path) => Self::opened(polymer_hook::next!(next, path.as_ptr(), flags)),
        }
    }

    unsafe fn openat(
        directory: c_int,
        path: *const c_char,
        flags: c_int,
        mode: mode_t,
        mut next: OpenatContext<'_>,
    ) -> c_int {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => Self::descriptor(Remote::open(&rest, flags)),
            Route::Local(path) => Self::opened(polymer_hook::next!(
                next,
                directory,
                path.as_ptr(),
                flags,
                mode
            )),
        }
    }

    unsafe fn openat_2(
        directory: c_int,
        path: *const c_char,
        flags: c_int,
        mut next: Openat2Context<'_>,
    ) -> c_int {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => Self::descriptor(Remote::open(&rest, flags)),
            Route::Local(path) => {
                Self::opened(polymer_hook::next!(next, directory, path.as_ptr(), flags))
            }
        }
    }

    unsafe fn creat(path: *const c_char, mode: mode_t, mut next: CreatContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::descriptor(Remote::open(
                &rest,
                libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC,
            )),
            Route::Local(path) => Self::opened(polymer_hook::next!(next, path.as_ptr(), mode)),
        }
    }

    unsafe fn fopen(
        path: *const c_char,
        mode: *const c_char,
        mut next: FopenContext<'_>,
    ) -> *mut FILE {
        match Self::route(path) {
            Route::Remote(rest) => {
                match Remote::open(&rest, Self::stream_flags(unsafe { CStr::from_ptr(mode) })) {
                    Ok(descriptor) => unsafe { libc::fdopen(descriptor, mode) },
                    Err(error) => Self::fail(error, std::ptr::null_mut()),
                }
            }
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), mode),
        }
    }

    unsafe fn freopen(
        path: *const c_char,
        mode: *const c_char,
        stream: *mut FILE,
        mut next: FreopenContext<'_>,
    ) -> *mut FILE {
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

    unsafe fn lstat(
        path: *const c_char,
        out: *mut libc::stat,
        mut next: LstatContext<'_>,
    ) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::stat_remote(&rest, out),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), out),
        }
    }

    unsafe fn stat64(
        path: *const c_char,
        out: *mut libc::stat,
        mut next: Stat64Context<'_>,
    ) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::stat_remote(&rest, out),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), out),
        }
    }

    unsafe fn lstat64(
        path: *const c_char,
        out: *mut libc::stat,
        mut next: Lstat64Context<'_>,
    ) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::stat_remote(&rest, out),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), out),
        }
    }

    /// Gives a VFS file the identity `stat` gives its path, which SQLite compares to detect a moved database.
    unsafe fn fstat(descriptor: c_int, out: *mut libc::stat, mut next: FstatContext<'_>) -> c_int {
        let status = polymer_hook::next!(next, descriptor, out);
        if status == 0
            && let Some(out) = unsafe { out.as_mut() }
            && let Some(path) = OPENED.get(&(out.st_dev, out.st_ino))
        {
            out.st_dev = Remote::DEVICE;
            out.st_ino = Remote::inode(&path);
        }
        status
    }

    unsafe fn fstatat(
        directory: c_int,
        path: *const c_char,
        out: *mut libc::stat,
        flags: c_int,
        mut next: FstatatContext<'_>,
    ) -> c_int {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => Self::stat_remote(&rest, out),
            Route::Local(path) => polymer_hook::next!(next, directory, path.as_ptr(), out, flags),
        }
    }

    unsafe fn statx(
        directory: c_int,
        path: *const c_char,
        flags: c_int,
        mask: c_uint,
        out: *mut c_void,
        mut next: StatxContext<'_>,
    ) -> c_int {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => match Remote::stat(&rest) {
                Ok(attributes) => {
                    Remote::fill_statx(&rest, &attributes, out.cast());
                    0
                }
                Err(error) => Self::fail(error, -1),
            },
            Route::Local(path) => {
                polymer_hook::next!(next, directory, path.as_ptr(), flags, mask, out)
            }
        }
    }

    unsafe fn access(path: *const c_char, mode: c_int, mut next: AccessContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::existing(&rest),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), mode),
        }
    }

    unsafe fn faccessat(
        directory: c_int,
        path: *const c_char,
        mode: c_int,
        flags: c_int,
        mut next: FaccessatContext<'_>,
    ) -> c_int {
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
            match Remote::open(
                &format!("{stem}{suffix}"),
                libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_CLOEXEC,
            ) {
                Err(Errno::EXIST) => continue,
                Err(error) => return Self::fail(error, -1),
                Ok(descriptor) => {
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            suffix.as_ptr().cast(),
                            template.add(suffix_at),
                            6,
                        )
                    };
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

    unsafe fn mkdirat(
        directory: c_int,
        path: *const c_char,
        mode: mode_t,
        mut next: MkdiratContext<'_>,
    ) -> c_int {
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

    unsafe fn unlinkat(
        directory: c_int,
        path: *const c_char,
        flags: c_int,
        mut next: UnlinkatContext<'_>,
    ) -> c_int {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => {
                Self::status(Remote::remove(&rest, flags & libc::AT_REMOVEDIR != 0))
            }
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
            Route::Remote(rest) => Self::status(Remote::stat(&rest).and_then(|attributes| {
                Remote::remove(&rest, attributes.kind == ItemKind::Directory)
            })),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr()),
        }
    }

    unsafe fn truncate(path: *const c_char, length: off_t, mut next: TruncateContext<'_>) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::resize(&rest, length),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), length),
        }
    }

    /// Resizes a proxied file through the server, since Android's proxy descriptors refuse to.
    unsafe fn ftruncate(descriptor: c_int, length: off_t, mut next: FtruncateContext<'_>) -> c_int {
        let status = polymer_hook::next!(next, descriptor, length);
        if status == 0 || unsafe { *libc::__errno() } != libc::ENOSYS {
            return status;
        }
        let mut file: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstat(descriptor, &mut file) } == 0
            && let Some(path) = OPENED.get(&(file.st_dev, file.st_ino))
        {
            return Self::resize(&path, length);
        }
        Self::fail(Errno::NOSYS, -1)
    }

    unsafe fn readlink(
        path: *const c_char,
        out: *mut c_char,
        size: usize,
        mut next: ReadlinkContext<'_>,
    ) -> isize {
        match Self::route(path) {
            Route::Remote(rest) => Self::read_link(&rest, out, size),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), out, size),
        }
    }

    unsafe fn readlinkat(
        directory: c_int,
        path: *const c_char,
        out: *mut c_char,
        size: usize,
        mut next: ReadlinkatContext<'_>,
    ) -> isize {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => Self::read_link(&rest, out, size),
            Route::Local(path) => polymer_hook::next!(next, directory, path.as_ptr(), out, size),
        }
    }

    unsafe fn utimensat(
        directory: c_int,
        path: *const c_char,
        times: *const timespec,
        flags: c_int,
        mut next: UtimensatContext<'_>,
    ) -> c_int {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => Self::existing(&rest),
            Route::Local(path) => polymer_hook::next!(next, directory, path.as_ptr(), times, flags),
        }
    }

    unsafe fn utimes(
        path: *const c_char,
        times: *const timeval,
        mut next: UtimesContext<'_>,
    ) -> c_int {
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

    unsafe fn statfs(
        path: *const c_char,
        out: *mut libc::statfs,
        mut next: StatfsContext<'_>,
    ) -> c_int {
        match Self::route(path) {
            Route::Remote(_) => polymer_hook::next!(next, Self::endpoint_root().as_ptr(), out),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), out),
        }
    }

    unsafe fn statvfs(
        path: *const c_char,
        out: *mut libc::statvfs,
        mut next: StatvfsContext<'_>,
    ) -> c_int {
        match Self::route(path) {
            Route::Remote(_) => polymer_hook::next!(next, Self::endpoint_root().as_ptr(), out),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), out),
        }
    }

    unsafe fn statvfs64(
        path: *const c_char,
        out: *mut libc::statvfs,
        mut next: Statvfs64Context<'_>,
    ) -> c_int {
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

    unsafe fn fchmodat(
        directory: c_int,
        path: *const c_char,
        mode: mode_t,
        flags: c_int,
        mut next: FchmodatContext<'_>,
    ) -> c_int {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => Self::set_readonly(&rest, mode),
            Route::Local(path) => polymer_hook::next!(next, directory, path.as_ptr(), mode, flags),
        }
    }

    unsafe fn chown(
        path: *const c_char,
        owner: uid_t,
        group: gid_t,
        mut next: ChownContext<'_>,
    ) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::existing(&rest),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), owner, group),
        }
    }

    unsafe fn lchown(
        path: *const c_char,
        owner: uid_t,
        group: gid_t,
        mut next: LchownContext<'_>,
    ) -> c_int {
        match Self::route(path) {
            Route::Remote(rest) => Self::existing(&rest),
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), owner, group),
        }
    }

    unsafe fn fchownat(
        directory: c_int,
        path: *const c_char,
        owner: uid_t,
        group: gid_t,
        flags: c_int,
        mut next: FchownatContext<'_>,
    ) -> c_int {
        match Self::route_at(directory, path) {
            Route::Remote(rest) => Self::existing(&rest),
            Route::Local(path) => {
                polymer_hook::next!(next, directory, path.as_ptr(), owner, group, flags)
            }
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

    /// Forgets any VFS directory `descriptor` stood for, when a local open has reused its number.
    fn opened(descriptor: c_int) -> c_int {
        if descriptor >= 0 {
            DIRECTORIES.remove(&descriptor);
        }
        descriptor
    }

    /// Makes `copy`, a duplicate of `descriptor`, stand for what `descriptor` does.
    fn copied(descriptor: c_int, copy: c_int) -> c_int {
        if copy >= 0 && copy != descriptor {
            match DIRECTORIES.get(&descriptor).map(|path| path.clone()) {
                Some(path) => DIRECTORIES.insert(copy, path),
                None => DIRECTORIES.remove(&copy).map(|(_, path)| path),
            };
        }
        copy
    }

    unsafe fn dup(descriptor: c_int, mut next: DupContext<'_>) -> c_int {
        Self::copied(descriptor, polymer_hook::next!(next, descriptor))
    }

    unsafe fn dup2(descriptor: c_int, copy: c_int, mut next: Dup2Context<'_>) -> c_int {
        Self::copied(descriptor, polymer_hook::next!(next, descriptor, copy))
    }

    unsafe fn dup3(
        descriptor: c_int,
        copy: c_int,
        flags: c_int,
        mut next: Dup3Context<'_>,
    ) -> c_int {
        Self::copied(
            descriptor,
            polymer_hook::next!(next, descriptor, copy, flags),
        )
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
        let sought = Self::listing(directory, |listing| {
            listing.position = (position.max(0) as usize).min(listing.entries.len())
        });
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
                let (filter, compare) =
                    unsafe { (std::mem::transmute(filter), std::mem::transmute(compare)) };
                Self::scan(&rest, list, filter, compare)
            }
            Route::Local(path) => polymer_hook::next!(next, path.as_ptr(), list, filter, compare),
        }
    }

    unsafe fn realpath(
        path: *const c_char,
        resolved: *mut c_char,
        mut next: RealpathContext<'_>,
    ) -> *mut c_char {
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
        match Self::rename_routes(Self::route(from), Self::route(to), true) {
            Ok((from, to)) => polymer_hook::next!(next, from.as_ptr(), to.as_ptr()),
            Err(result) => result,
        }
    }

    unsafe fn renameat(
        from_directory: c_int,
        from: *const c_char,
        to_directory: c_int,
        to: *const c_char,
        mut next: RenameatContext<'_>,
    ) -> c_int {
        match Self::rename_routes(
            Self::route_at(from_directory, from),
            Self::route_at(to_directory, to),
            true,
        ) {
            Ok((from, to)) => polymer_hook::next!(
                next,
                from_directory,
                from.as_ptr(),
                to_directory,
                to.as_ptr()
            ),
            Err(result) => result,
        }
    }

    /// Sends `renameat2`, which a guest can only reach this way before Android 11, through its hook.
    #[allow(clippy::too_many_arguments)]
    unsafe fn syscall(
        number: c_long,
        a: usize,
        b: usize,
        c: usize,
        d: usize,
        e: usize,
        f: usize,
        mut next: SyscallContext<'_>,
    ) -> c_long {
        match number {
            libc::SYS_renameat2 => unsafe {
                renameat2(
                    a as c_int,
                    b as *const c_char,
                    c as c_int,
                    d as *const c_char,
                    e as c_uint,
                )
            }
            .into(),
            _ => polymer_hook::next!(next, number, a, b, c, d, e, f),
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
        match Self::rename_routes(
            Self::route_at(from_directory, from),
            Self::route_at(to_directory, to),
            flags & libc::RENAME_NOREPLACE as c_uint == 0,
        ) {
            Ok((from, to)) => polymer_hook::next!(
                next,
                from_directory,
                from.as_ptr(),
                to_directory,
                to.as_ptr(),
                flags
            ),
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
        match (
            Self::local(Self::route_at(from_directory, from)),
            Self::local(Self::route_at(to_directory, to)),
        ) {
            (Ok(from), Ok(to)) => polymer_hook::next!(
                next,
                from_directory,
                from.as_ptr(),
                to_directory,
                to.as_ptr(),
                flags
            ),
            (Err(error), _) | (_, Err(error)) => Self::fail(error, -1),
        }
    }

    unsafe fn symlink(
        target: *const c_char,
        path: *const c_char,
        mut next: SymlinkContext<'_>,
    ) -> c_int {
        match Self::local(Self::route(path)) {
            Ok(path) => polymer_hook::next!(next, target, path.as_ptr()),
            Err(error) => Self::fail(error, -1),
        }
    }

    unsafe fn symlinkat(
        target: *const c_char,
        directory: c_int,
        path: *const c_char,
        mut next: SymlinkatContext<'_>,
    ) -> c_int {
        match Self::local(Self::route_at(directory, path)) {
            Ok(path) => polymer_hook::next!(next, target, directory, path.as_ptr()),
            Err(error) => Self::fail(error, -1),
        }
    }
}
