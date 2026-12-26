use super::{Route, Vfs, remote::Remote};
use crate::Logcat;
use libc::{c_char, c_int};
use polymer_hook::{
    TerminalDetour, TerminalLifecycle,
    android::{ImportDetour, ImportTable},
};
use std::{
    ffi::{CString, c_void},
    fs,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    sync::OnceLock,
};

type Dlopen = unsafe extern "C" fn(*const c_char, c_int) -> *mut c_void;
type LoaderDlopen = unsafe extern "C" fn(*const c_char, c_int, *const c_void) -> *mut c_void;

static LOADER: OnceLock<LoaderDlopen> = OnceLock::new();

/// Libraries the guest loads from the VFS, whose files the linker opens without the hooked imports.
pub(super) struct Library;

impl Library {
    pub(super) fn install() {
        ImportTable::resolve_loads(Self::file);
        let Some(loader) = ImportTable::bound("/libdl.so", c"__loader_dlopen") else {
            Logcat::info("libdl does not import the linker's dlopen");
            return;
        };
        let _ = LOADER
            .set(unsafe { std::mem::transmute::<*mut c_void, LoaderDlopen>(loader.as_ptr()) });
        let _ = ImportDetour::<Dlopen>::create(
            unsafe { ImportDetour::symbol(c"dlopen") },
            Self::dlopen,
        )
        .enable();
    }

    /// Gives [`Self::load`] the caller's address, from which the linker picks the namespace to load into.
    #[unsafe(naked)]
    unsafe extern "C" fn dlopen(path: *const c_char, flags: c_int) -> *mut c_void {
        core::arch::naked_asm!("mov x2, x30", "b {load}", load = sym Self::load)
    }

    unsafe extern "C" fn load(
        path: *const c_char,
        flags: c_int,
        caller: *const c_void,
    ) -> *mut c_void {
        let loader = LOADER
            .get()
            .expect("dlopen is redirected once its loader is known");
        let Some(file) = Self::file(path) else {
            return unsafe { loader(path, flags, caller) };
        };
        let handle = unsafe { loader(file.as_ptr(), flags, caller) };
        if !handle.is_null() {
            ImportTable::target(&file.to_string_lossy());
        }
        handle
    }

    /// The path of the file behind the VFS file `path`.
    fn file(path: *const c_char) -> Option<CString> {
        let Route::Remote(rest) = Vfs::route(path) else {
            return None;
        };
        let descriptor = Remote::open(&rest, libc::O_RDONLY | libc::O_CLOEXEC).ok()?;
        let descriptor = unsafe { OwnedFd::from_raw_fd(descriptor) };
        let file = fs::read_link(format!("/proc/self/fd/{}", descriptor.as_raw_fd())).ok()?;
        CString::new(file.into_os_string().into_encoded_bytes()).ok()
    }
}
