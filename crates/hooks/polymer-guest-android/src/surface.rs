use crate::Logcat;
use jni::{
    JNIEnv,
    objects::{GlobalRef, JClass, JObject, JStaticMethodID},
    signature::{Primitive, ReturnType},
    sys::{jobject, jvalue},
};
use ndk_sys::ANativeWindow;
use polymer_hook::{
    TerminalDetour, TerminalLifecycle,
    android::{ImportDetour, ImportTable},
};
use polymer_ipc::{LocalSocket, Message, StreamReady};
use polymer_protocol::{
    AdapterLuid, DmaBufLayout, ExternalImageKind, GraphicsHook, MAX_IMAGE_SLOTS, SurfaceId,
};
use std::{
    collections::HashSet,
    io,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

pub(crate) struct Surface;

static SCREENS: OnceLock<Screens> = OnceLock::new();

/// The session's screens, whose windows stand in for the surfaces the guest renders to.
/// Announcing a screen on the session's capture socket offers it to the
/// compositor, and the open connection keeps it offered until this process exits.
struct Screens {
    session: String,
    hook: Option<GraphicsHook>,
    announced: Mutex<HashSet<u32>>,
    /// `GuestSurface`, its `screen(Surface)` and its `window(int)`.
    class: GlobalRef,
    screen: JStaticMethodID,
    window: JStaticMethodID,
}

impl Screens {
    fn announce(&'static self, index: u32, width: i32, height: i32) {
        if !self
            .announced
            .lock()
            .expect("announced screens are never poisoned")
            .insert(index)
        {
            return;
        }
        let Some(hook) = self.hook else {
            Logcat::info("no graphics hook to announce the screen with");
            return;
        };
        let spawned = std::thread::Builder::new()
            .name("polymer-screen".to_owned())
            .spawn(move || {
                if let Err(error) = self.connect(hook, index, width as u32, height as u32) {
                    Logcat::info(&format!("screen announcement ended: {error}"));
                }
            });
        if let Err(error) = spawned {
            Logcat::info(&format!("screen announcement failed to start: {error}"));
        }
    }

    /// The window standing in for `surface`, with its screen's index, or `None` when no screen does.
    fn substitute<'local>(
        &self,
        env: &mut JNIEnv<'local>,
        surface: &JObject,
    ) -> Option<(u32, JObject<'local>)> {
        let class = <&JClass>::from(self.class.as_obj());
        let found = (|| {
            // SAFETY: `screen` is `GuestSurface.screen(Surface): int`.
            let index = unsafe {
                env.call_static_method_unchecked(
                    class,
                    self.screen,
                    ReturnType::Primitive(Primitive::Int),
                    &[jvalue {
                        l: surface.as_raw(),
                    }],
                )
            }?
            .i()?;
            if index < 0 {
                return Ok(None);
            }
            // SAFETY: `window` is `GuestSurface.window(int): Surface`.
            let window = unsafe {
                env.call_static_method_unchecked(
                    class,
                    self.window,
                    ReturnType::Object,
                    &[jvalue { i: index }],
                )
            }?
            .l()?;
            Ok::<_, jni::errors::Error>((!window.is_null()).then_some((index as u32, window)))
        })();
        found.unwrap_or_else(|error| {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
            Logcat::info(&format!("no screen for the surface: {error}"));
            None
        })
    }

    fn connect(&self, hook: GraphicsHook, index: u32, width: u32, height: u32) -> io::Result<()> {
        let mut socket = LocalSocket::connect(&self.session)?;
        let Message::Hello(_) = socket.receive()? else {
            return Err(io::Error::other("the capture socket did not greet"));
        };
        socket.send(Message::StreamReady(StreamReady {
            surface_id: SurfaceId::logical(index),
            adapter_luid: AdapterLuid {
                low_part: 0,
                high_part: 0,
            },
            dma_buf: DmaBufLayout::default(),
            source_window: 1,
            hook,
            width,
            height,
            format: 0,
            image_kind: ExternalImageKind::ImageReader,
            slot_count: 0,
            image_handles: [0; MAX_IMAGE_SLOTS],
            timeline_semaphore_handle: 0,
            consumer_semaphore_handle: 0,
            bottom_up: false,
        }))?;
        loop {
            if let Message::StreamAccepted = socket.receive()? {
                Logcat::info(&format!("screen {index} {width}x{height} accepted"));
            }
        }
    }
}

polymer_hook::chain_hooks! {
    #![order(reverse)]
    #![cfg_attr(target_os = "android", detour(ImportDetour<_>))]
    #[installer]
    pub(crate) struct SurfaceInstallation;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<NativeWindowFromSurfaceTerminalFn>::symbol(c"ANativeWindow_fromSurface") }), fallback = std::ptr::null_mut())]
    #[infix(Surface::from_surface)]
    pub(crate) unsafe extern "C" fn native_window_from_surface(env: *mut jni::sys::JNIEnv, surface: jobject) -> *mut ANativeWindow;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<NativeWindowSetBuffersGeometryTerminalFn>::symbol(c"ANativeWindow_setBuffersGeometry") }), fallback = 0)]
    #[infix(Surface::set_buffers_geometry)]
    pub(crate) unsafe extern "C" fn native_window_set_buffers_geometry(window: *mut ANativeWindow, width: i32, height: i32, format: i32) -> i32;
}

/// The framework's own conversion of a `Surface` to its window, which Java EGL and `NativeActivity` call.
struct FrameworkWindow;

static FRAMEWORK_WINDOW: AtomicUsize = AtomicUsize::new(0);

impl FrameworkWindow {
    const LIBRARY: &str = "/libandroid_runtime.so";
    const SYMBOL: &std::ffi::CStr =
        c"_ZN7android36android_view_Surface_getNativeWindowEP7_JNIEnvP8_jobject";

    fn install() {
        let Some(original) = ImportTable::bound(Self::LIBRARY, Self::SYMBOL) else {
            Logcat::info("the framework does not import its surface windows");
            return;
        };
        FRAMEWORK_WINDOW.store(original.as_ptr() as usize, Ordering::Release);
        ImportTable::target(Self::LIBRARY);
        let _ = ImportDetour::create(
            original.as_ptr() as usize,
            Self::native_window as *const () as usize,
        )
        .enable();
    }

    /// Runs the original on the surface [`Self::substitute`] gives. The window returns through `x8`, which it keeps.
    #[unsafe(naked)]
    unsafe extern "C" fn native_window() {
        core::arch::naked_asm!(
            "stp x29, x30, [sp, #-32]!",
            "mov x29, sp",
            "stp x0, x8, [sp, #16]",
            "bl {substitute}",
            "mov x1, x0",
            "ldp x0, x8, [sp, #16]",
            "ldp x29, x30, [sp], #32",
            "adrp x16, {original}",
            "ldr x16, [x16, :lo12:{original}]",
            "br x16",
            substitute = sym Self::substitute,
            original = sym FRAMEWORK_WINDOW,
        );
    }

    unsafe extern "C" fn substitute(raw: *mut jni::sys::JNIEnv, surface: jobject) -> jobject {
        let Some(screens) = SCREENS.get().filter(|_| !surface.is_null()) else {
            return surface;
        };
        // SAFETY: the framework passes its thread's `JNIEnv` and a reference to a surface.
        let (mut env, object) = unsafe {
            (
                JNIEnv::from_raw(raw).expect("the framework passes its JNIEnv"),
                JObject::from_raw(surface),
            )
        };
        let Some((index, substitute)) = screens.substitute(&mut env, &object) else {
            return surface;
        };
        let (width, height) = unsafe {
            let window = ndk_sys::ANativeWindow_fromSurface(raw.cast(), substitute.as_raw().cast());
            let size = (
                ndk_sys::ANativeWindow_getWidth(window),
                ndk_sys::ANativeWindow_getHeight(window),
            );
            ndk_sys::ANativeWindow_release(window);
            size
        };
        Logcat::info(&format!(
            "framework window of screen {index} {width}x{height}"
        ));
        screens.announce(index, width, height);
        substitute.into_raw()
    }
}

impl Surface {
    pub(crate) fn substitute(
        class: GlobalRef,
        screen: JStaticMethodID,
        window: JStaticMethodID,
        session: String,
        graphics: i32,
    ) {
        let hook = GraphicsHook::ALL
            .into_iter()
            .find(|hook| i32::from(hook.class()) == graphics);
        let _ = SCREENS.set(Screens {
            session,
            hook,
            announced: Mutex::default(),
            class,
            screen,
            window,
        });
        if let Err(error) = SurfaceInstallation::install() {
            Logcat::info(&format!("surface hooks failed to install: {error:?}"));
        }
        FrameworkWindow::install();
    }

    unsafe fn from_surface(
        raw: *mut jni::sys::JNIEnv,
        surface: jobject,
        mut next: NativeWindowFromSurfaceContext<'_>,
    ) -> *mut ANativeWindow {
        // SAFETY: `ANativeWindow_fromSurface` is called with its thread's `JNIEnv` and a local reference to a surface.
        let (mut env, surface) = unsafe {
            (
                JNIEnv::from_raw(raw).expect("the caller passes its JNIEnv"),
                JObject::from_raw(surface),
            )
        };
        let substitute = SCREENS.get().and_then(|screens| {
            screens
                .substitute(&mut env, &surface)
                .map(|found| (screens, found))
        });
        let target = substitute
            .as_ref()
            .map_or(surface.as_raw(), |(_, (_, window))| window.as_raw());
        let window = polymer_hook::next!(next, raw, target);
        let (width, height) = unsafe {
            (
                ndk_sys::ANativeWindow_getWidth(window),
                ndk_sys::ANativeWindow_getHeight(window),
            )
        };
        Logcat::info(&format!(
            "ANativeWindow_fromSurface -> {window:?} {width}x{height}"
        ));
        if let Some((screens, (index, substitute))) = substitute {
            let _ = env.delete_local_ref(substitute);
            screens.announce(index, width, height);
        }
        window
    }

    unsafe fn set_buffers_geometry(
        _window: *mut ANativeWindow,
        width: i32,
        height: i32,
        format: i32,
        _next: NativeWindowSetBuffersGeometryContext<'_>,
    ) -> i32 {
        Logcat::info(&format!(
            "refused setBuffersGeometry {width}x{height} {format}"
        ));
        0
    }
}
