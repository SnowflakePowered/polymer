use crate::Logcat;
use dashmap::DashMap;
use libc::{c_char, c_int, mode_t, off_t};
use polymer_vfs_server::wire::{Request, Response};
use rustix::io::Errno;
use std::{
    ffi::{CStr, CString},
    path::PathBuf,
    sync::{LazyLock, OnceLock},
};

mod hooks;
mod library;
mod listing;
mod remote;

use hooks::VfsInstallation;
use library::Library;
use remote::Remote;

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
        self.mapped
            .as_ref()
            .map_or(self.original, |mapped| mapped.as_ptr())
    }
}

/// The remote path of each descriptor that stands for a VFS directory, which `*at` calls resolve against.
static DIRECTORIES: LazyLock<DashMap<c_int, String>> = LazyLock::new(DashMap::new);

/// The remote path of each opened VFS file, by the device and inode of the file behind it.
static OPENED: LazyLock<DashMap<(u64, u64), String>> = LazyLock::new(DashMap::new);

impl Vfs {
    pub(crate) fn configure(
        identities: Vec<(String, String)>,
        excluded: Vec<String>,
        endpoint: String,
        socket: String,
    ) {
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
        Library::install();
    }

    fn under<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
        path.strip_prefix(prefix)
            .filter(|tail| tail.is_empty() || tail.starts_with('/'))
    }

    fn remote(&self, path: &str) -> Option<String> {
        Self::under(path, &self.endpoint).map(|rest| match rest {
            "" => "/".to_owned(),
            rest => rest.to_owned(),
        })
    }

    fn endpoint_root() -> CString {
        let vfs = VFS
            .get()
            .expect("remote paths need a configured filesystem");
        CString::new(vfs.endpoint.as_str()).expect("paths hold no NUL")
    }

    /// Routes `path` by its normal form, so `.` and `..` cannot step past a mapping or an exclusion
    /// and the server is sent normal paths.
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
        let normal;
        let text = match text.starts_with('/')
            && text
                .split('/')
                .skip(1)
                .any(|part| matches!(part, "" | "." | ".."))
        {
            true => {
                normal = Self::normal(text.as_bytes())
                    .into_string()
                    .expect("normalized from UTF-8");
                normal.as_str()
            }
            false => text,
        };
        if let Some(rest) = vfs.remote(text) {
            return Route::Remote(rest);
        }
        if vfs
            .excluded
            .iter()
            .any(|excluded| Self::under(text, excluded).is_some())
        {
            return unchanged;
        }
        for (from, to) in &vfs.identities {
            let Some(tail) = Self::under(text, from) else {
                continue;
            };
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

    fn resize(rest: &str, length: off_t) -> c_int {
        Self::status(Remote::change(&Request::SetAttributes {
            path: Remote::units(rest),
            size: Some(length as u64),
            readonly: None,
        }))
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
        match Remote::call(&Request::ReadLink {
            path: Remote::units(rest),
        }) {
            Ok((Response::Link(target), _)) => {
                let length = target.len().min(size);
                unsafe { std::ptr::copy_nonoverlapping(target.as_ptr().cast(), out, length) };
                length as isize
            }
            Ok(_) => Self::fail(Errno::IO, -1),
            Err(error) => Self::fail(error, -1),
        }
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
        let text = if parts.is_empty() {
            b"/".to_vec()
        } else {
            parts
                .iter()
                .flat_map(|part| [&b"/"[..], part].concat())
                .collect()
        };
        CString::new(text).expect("paths hold no NUL")
    }

    fn rename_routes(from: Route, to: Route, replace: bool) -> Result<(Path, Path), c_int> {
        match (from, to) {
            (Route::Local(from), Route::Local(to)) => Ok((from, to)),
            (Route::Remote(from), Route::Remote(to)) => {
                Err(Self::status(Remote::rename(&from, &to, replace)))
            }
            _ => Err(Self::fail(Errno::XDEV, -1)),
        }
    }
}
