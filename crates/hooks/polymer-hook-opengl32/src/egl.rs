//! EGL entry points interposed through `LD_PRELOAD`, for guests that render
//! through EGL on X11.

use crate::glx::Next;
use polymer_producer_opengl::GlxSwapchain;
use std::ffi::c_void;

type SwapBuffers = unsafe extern "C" fn(*mut c_void, *mut c_void) -> u32;
type DestroyContext = unsafe extern "C" fn(*mut c_void, *mut c_void) -> u32;
type CreateWindowSurface =
    unsafe extern "C" fn(*mut c_void, *mut c_void, u64, *const i32) -> *mut c_void;
type CreatePlatformWindowSurface =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *const c_void) -> *mut c_void;
type GetCurrentContext = unsafe extern "C" fn() -> *mut c_void;

fn current_context() -> *mut c_void {
    unsafe { Next::resolve::<GetCurrentContext>(c"eglGetCurrentContext") }
        .map_or(std::ptr::null_mut(), |current| unsafe { current() })
}

/// # Safety
/// Called by the guest with eglSwapBuffers's contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eglSwapBuffers(display: *mut c_void, surface: *mut c_void) -> u32 {
    Next::initialize();
    unsafe { GlxSwapchain::present(surface as u64, current_context() as usize) };
    unsafe { Next::resolve::<SwapBuffers>(c"eglSwapBuffers") }
        .map_or(0, |next| unsafe { next(display, surface) })
}

/// # Safety
/// Called by the guest with eglDestroyContext's contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eglDestroyContext(display: *mut c_void, context: *mut c_void) -> u32 {
    unsafe { GlxSwapchain::destroy_context(context as usize, current_context() == context) };
    unsafe { Next::resolve::<DestroyContext>(c"eglDestroyContext") }
        .map_or(0, |next| unsafe { next(display, context) })
}

/// # Safety
/// Called by the guest with eglCreateWindowSurface's contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eglCreateWindowSurface(
    display: *mut c_void,
    config: *mut c_void,
    window: u64,
    attributes: *const i32,
) -> *mut c_void {
    let Some(next) = (unsafe { Next::resolve::<CreateWindowSurface>(c"eglCreateWindowSurface") })
    else {
        return std::ptr::null_mut();
    };
    let surface = unsafe { next(display, config, window, attributes) };
    if !surface.is_null() {
        GlxSwapchain::window_created(surface as u64, window);
    }
    surface
}

/// # Safety
/// Called by the guest with eglCreatePlatformWindowSurface's contract, on
/// the X11 platform.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eglCreatePlatformWindowSurface(
    display: *mut c_void,
    config: *mut c_void,
    window: *mut c_void,
    attributes: *const c_void,
) -> *mut c_void {
    unsafe {
        create_platform_surface(
            c"eglCreatePlatformWindowSurface",
            display,
            config,
            window,
            attributes,
        )
    }
}

/// # Safety
/// Called by the guest with eglCreatePlatformWindowSurfaceEXT's contract,
/// on the X11 platform.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eglCreatePlatformWindowSurfaceEXT(
    display: *mut c_void,
    config: *mut c_void,
    window: *mut c_void,
    attributes: *const c_void,
) -> *mut c_void {
    unsafe {
        create_platform_surface(
            c"eglCreatePlatformWindowSurfaceEXT",
            display,
            config,
            window,
            attributes,
        )
    }
}

unsafe fn create_platform_surface(
    name: &std::ffi::CStr,
    display: *mut c_void,
    config: *mut c_void,
    window: *mut c_void,
    attributes: *const c_void,
) -> *mut c_void {
    let Some(next) = (unsafe { Next::resolve::<CreatePlatformWindowSurface>(name) }) else {
        return std::ptr::null_mut();
    };
    let surface = unsafe { next(display, config, window, attributes) };
    if !surface.is_null() && !window.is_null() {
        GlxSwapchain::window_created(surface as u64, u64::from(unsafe { *window.cast::<u32>() }));
    }
    surface
}
