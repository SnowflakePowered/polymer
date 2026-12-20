use std::{
    ffi::{CStr, OsStr},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
    sync::OnceLock,
};

/// The host's GL vendor-neutral dispatch libraries, which OpenGL guests load
/// in place of any copies they bundle.
pub(super) struct HostGl;

impl HostGl {
    const LIBRARIES: [&CStr; 6] = [
        c"libGLdispatch.so.0",
        c"libGLESv2.so.2",
        c"libEGL.so.1",
        c"libGL.so.1",
        c"libGLX.so.0",
        c"libOpenGL.so.0",
    ];

    /// Paths the host's dynamic loader resolves the libraries to.
    pub(super) fn libraries() -> &'static [PathBuf] {
        static LIBRARIES: OnceLock<Vec<PathBuf>> = OnceLock::new();
        LIBRARIES.get_or_init(|| {
            Self::LIBRARIES
                .into_iter()
                .filter_map(Self::resolve)
                .collect()
        })
    }

    fn resolve(name: &CStr) -> Option<PathBuf> {
        // SAFETY: `name` is NUL-terminated, the handle stays open for the life
        // of the process, and the origin buffer is the PATH_MAX bytes dlinfo writes.
        unsafe {
            let handle = libc::dlopen(name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
            if handle.is_null() {
                return None;
            }
            let mut origin = [0 as libc::c_char; libc::PATH_MAX as usize];
            if libc::dlinfo(handle, libc::RTLD_DI_ORIGIN, origin.as_mut_ptr().cast()) != 0 {
                return None;
            }
            let directory = CStr::from_ptr(origin.as_ptr());
            Some(
                PathBuf::from(OsStr::from_bytes(directory.to_bytes()))
                    .join(OsStr::from_bytes(name.to_bytes())),
            )
        }
    }
}
