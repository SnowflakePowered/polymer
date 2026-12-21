//! GLX entry points interposed through `LD_PRELOAD`. Loaders that resolve
//! GLX or EGL through `dlsym` on a library handle bypass symbol
//! interposition, so `dlsym` and the `GetProcAddress` entry points hand out
//! these entry points too.

use polymer_producer_opengl::GlxSwapchain;
use std::ffi::{CStr, c_char, c_void};
use std::sync::{Once, OnceLock};

type Dlsym = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void;
type SwapBuffers = unsafe extern "C" fn(*mut c_void, u64);
type DestroyContext = unsafe extern "C" fn(*mut c_void, *mut c_void);
type CreateWindow = unsafe extern "C" fn(*mut c_void, *mut c_void, u64, *const i32) -> u64;
type GetCurrentContext = unsafe extern "C" fn() -> *mut c_void;
type GetProcAddress = unsafe extern "C" fn(*const u8) -> *mut c_void;

pub(crate) struct Next;

impl Next {
    fn dlsym() -> Dlsym {
        static DLSYM: OnceLock<Dlsym> = OnceLock::new();
        *DLSYM.get_or_init(|| {
            let symbol = [c"GLIBC_2.34", c"GLIBC_2.17"]
                .into_iter()
                .map(|version| unsafe {
                    libc::dlvsym(libc::RTLD_NEXT, c"dlsym".as_ptr(), version.as_ptr())
                })
                .find(|symbol| !symbol.is_null())
                .expect("glibc exports dlsym");
            unsafe { std::mem::transmute::<*mut c_void, Dlsym>(symbol) }
        })
    }

    /// The definition this library shadows, from libGL once it is loaded.
    pub(crate) unsafe fn resolve<T: Copy>(name: &CStr) -> Option<T> {
        let mut symbol = unsafe { Self::dlsym()(libc::RTLD_NEXT, name.as_ptr()) };
        for library in [c"libGL.so.1", c"libEGL.so.1"] {
            if !symbol.is_null() {
                break;
            }
            let library =
                unsafe { libc::dlopen(library.as_ptr(), libc::RTLD_NOLOAD | libc::RTLD_LAZY) };
            if !library.is_null() {
                symbol = unsafe { Self::dlsym()(library, name.as_ptr()) };
            }
        }
        if symbol.is_null()
            && name.to_bytes().starts_with(b"egl")
            && let Some(next) = unsafe { Self::resolve::<GetProcAddress>(c"eglGetProcAddress") }
        {
            symbol = unsafe { next(name.as_ptr().cast()) };
        }
        (!symbol.is_null()).then(|| unsafe { std::mem::transmute_copy(&symbol) })
    }

    fn replacement(name: &CStr) -> Option<*mut c_void> {
        let entry: *mut c_void = match name.to_bytes() {
            b"glXSwapBuffers" => glXSwapBuffers as *mut c_void,
            b"glXDestroyContext" => glXDestroyContext as *mut c_void,
            b"glXCreateWindow" => glXCreateWindow as *mut c_void,
            b"glXGetProcAddress" => glXGetProcAddress as *mut c_void,
            b"glXGetProcAddressARB" => glXGetProcAddressARB as *mut c_void,
            b"eglSwapBuffers" => crate::egl::eglSwapBuffers as *mut c_void,
            b"eglDestroyContext" => crate::egl::eglDestroyContext as *mut c_void,
            b"eglCreateWindowSurface" => crate::egl::eglCreateWindowSurface as *mut c_void,
            b"eglCreatePlatformWindowSurface" => {
                crate::egl::eglCreatePlatformWindowSurface as *mut c_void
            }
            b"eglCreatePlatformWindowSurfaceEXT" => {
                crate::egl::eglCreatePlatformWindowSurfaceEXT as *mut c_void
            }
            b"eglGetProcAddress" => eglGetProcAddress as *mut c_void,
            _ => return None,
        };
        Some(entry)
    }

    pub(crate) fn initialize() {
        static TRACING: Once = Once::new();
        TRACING.call_once(|| {
            polymer_hook::telemetry::init_file_tracing(polymer_hook::config::log_file(
                polymer_hook::config::OPENGL_LOG_FILE,
            ));
        });
    }

    unsafe fn procedure(name: *const u8, real: &CStr) -> *mut c_void {
        if name.is_null() {
            return std::ptr::null_mut();
        }
        if let Some(entry) = Self::replacement(unsafe { CStr::from_ptr(name.cast()) }) {
            return entry;
        }
        unsafe { Self::resolve::<GetProcAddress>(real) }
            .map_or(std::ptr::null_mut(), |next| unsafe { next(name) })
    }
}

impl Next {
    extern "C" fn next() -> Dlsym {
        Self::dlsym()
    }

    unsafe extern "C" fn lookup(handle: *mut c_void, name: *const c_char) -> *mut c_void {
        if !name.is_null()
            && let Some(entry) = Self::replacement(unsafe { CStr::from_ptr(name) })
        {
            return entry;
        }
        unsafe { Self::dlsym()(handle, name) }
    }
}

/// # Safety
/// Called by the guest with dlsym's contract. glibc resolves `RTLD_NEXT`
/// from its caller's return address, so those lookups jump to it with the
/// guest's return address intact rather than calling it from here.
#[unsafe(no_mangle)]
#[unsafe(naked)]
pub unsafe extern "C" fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void {
    #[cfg(target_arch = "aarch64")]
    core::arch::naked_asm!(
        "cmn x0, #1",
        "b.eq 1f",
        "b {lookup}",
        "1:",
        "stp x0, x1, [sp, #-32]!",
        "str x30, [sp, #16]",
        "bl {next}",
        "mov x16, x0",
        "ldr x30, [sp, #16]",
        "ldp x0, x1, [sp], #32",
        "br x16",
        lookup = sym Next::lookup,
        next = sym Next::next,
    );
    #[cfg(target_arch = "x86_64")]
    core::arch::naked_asm!(
        "cmp rdi, -1",
        "jne {lookup}",
        "push rdi",
        "push rsi",
        "sub rsp, 8",
        "call {next}",
        "add rsp, 8",
        "pop rsi",
        "pop rdi",
        "jmp rax",
        lookup = sym Next::lookup,
        next = sym Next::next,
    );
}

/// # Safety
/// Called by the guest with glXSwapBuffers's contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn glXSwapBuffers(display: *mut c_void, drawable: u64) {
    Next::initialize();
    let context = unsafe { Next::resolve::<GetCurrentContext>(c"glXGetCurrentContext") }
        .map_or(std::ptr::null_mut(), |current| unsafe { current() });
    unsafe { GlxSwapchain::present(drawable, context as usize) };
    if let Some(next) = unsafe { Next::resolve::<SwapBuffers>(c"glXSwapBuffers") } {
        unsafe { next(display, drawable) };
    }
}

/// # Safety
/// Called by the guest with glXDestroyContext's contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn glXDestroyContext(display: *mut c_void, context: *mut c_void) {
    let current = unsafe { Next::resolve::<GetCurrentContext>(c"glXGetCurrentContext") }
        .is_some_and(|current| unsafe { current() } == context);
    unsafe { GlxSwapchain::destroy_context(context as usize, current) };
    if let Some(next) = unsafe { Next::resolve::<DestroyContext>(c"glXDestroyContext") } {
        unsafe { next(display, context) };
    }
}

/// # Safety
/// Called by the guest with glXCreateWindow's contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn glXCreateWindow(
    display: *mut c_void,
    config: *mut c_void,
    window: u64,
    attributes: *const i32,
) -> u64 {
    let Some(next) = (unsafe { Next::resolve::<CreateWindow>(c"glXCreateWindow") }) else {
        return 0;
    };
    let drawable = unsafe { next(display, config, window, attributes) };
    if drawable != 0 {
        GlxSwapchain::window_created(drawable, window);
    }
    drawable
}

/// # Safety
/// Called by the guest with glXGetProcAddress's contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn glXGetProcAddress(name: *const u8) -> *mut c_void {
    unsafe { Next::procedure(name, c"glXGetProcAddress") }
}

/// # Safety
/// Called by the guest with eglGetProcAddress's contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eglGetProcAddress(name: *const u8) -> *mut c_void {
    unsafe { Next::procedure(name, c"eglGetProcAddress") }
}

/// # Safety
/// Called by the guest with glXGetProcAddressARB's contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn glXGetProcAddressARB(name: *const u8) -> *mut c_void {
    unsafe { Next::procedure(name, c"glXGetProcAddressARB") }
}
