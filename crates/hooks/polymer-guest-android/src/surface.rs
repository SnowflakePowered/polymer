use crate::Logcat;
use jni_sys::{JNIEnv, jclass, jmethodID, jobject};
use ndk_sys::ANativeWindow;
use polymer_hook::android::ImportDetour;
use polymer_ipc::{LocalSocket, Message, StreamReady};
use polymer_protocol::{AdapterLuid, DmaBufLayout, ExternalImageKind, GraphicsHook, MAX_IMAGE_SLOTS, SurfaceId};
use std::{
    collections::HashSet,
    io,
    sync::{Mutex, OnceLock},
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
    class: usize,
    screen: usize,
    window: usize,
}

impl Screens {
    fn announce(&'static self, index: u32, width: i32, height: i32) {
        if !self.announced.lock().expect("announced screens are never poisoned").insert(index) {
            return;
        }
        let Some(hook) = self.hook else {
            Logcat::info("no graphics hook to announce the screen with");
            return;
        };
        let spawned = std::thread::Builder::new().name("polymer-screen".to_owned()).spawn(move || {
            if let Err(error) = self.connect(hook, index, width as u32, height as u32) {
                Logcat::info(&format!("screen announcement ended: {error}"));
            }
        });
        if let Err(error) = spawned {
            Logcat::info(&format!("screen announcement failed to start: {error}"));
        }
    }

    /// The window standing in for `surface`, with its screen's index, or `None` when no screen does.
    unsafe fn substitute(&self, env: *mut JNIEnv, surface: jobject) -> Option<(u32, jobject)> {
        let functions = unsafe { &**env };
        let arguments = [jni_sys::jvalue { l: surface }];
        let index = unsafe { (functions.CallStaticIntMethodA.unwrap())(env, self.class as jclass, self.screen as jmethodID, arguments.as_ptr()) };
        if unsafe { Self::threw(env) } || index < 0 {
            return None;
        }
        let arguments = [jni_sys::jvalue { i: index }];
        let window = unsafe { (functions.CallStaticObjectMethodA.unwrap())(env, self.class as jclass, self.window as jmethodID, arguments.as_ptr()) };
        if unsafe { Self::threw(env) } || window.is_null() {
            return None;
        }
        Some((index as u32, window))
    }

    unsafe fn threw(env: *mut JNIEnv) -> bool {
        let functions = unsafe { &**env };
        let threw = unsafe { (functions.ExceptionCheck.unwrap())(env) } != 0;
        if threw {
            unsafe { (functions.ExceptionDescribe.unwrap())(env) };
            unsafe { (functions.ExceptionClear.unwrap())(env) };
        }
        threw
    }

    fn connect(&self, hook: GraphicsHook, index: u32, width: u32, height: u32) -> io::Result<()> {
        let mut socket = LocalSocket::connect(&self.session)?;
        let Message::Hello(_) = socket.receive()? else {
            return Err(io::Error::other("the capture socket did not greet"));
        };
        socket.send(Message::StreamReady(StreamReady {
            surface_id: SurfaceId::logical(index),
            adapter_luid: AdapterLuid { low_part: 0, high_part: 0 },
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
    pub(crate) unsafe extern "C" fn native_window_from_surface(env: *mut JNIEnv, surface: jobject) -> *mut ANativeWindow;

    #[trampoline]
    #[terminal(installed(target = unsafe { ImportDetour::<NativeWindowSetBuffersGeometryTerminalFn>::symbol(c"ANativeWindow_setBuffersGeometry") }), fallback = 0)]
    #[infix(Surface::set_buffers_geometry)]
    pub(crate) unsafe extern "C" fn native_window_set_buffers_geometry(window: *mut ANativeWindow, width: i32, height: i32, format: i32) -> i32;
}

impl Surface {
    pub(crate) fn substitute(class: jclass, screen: jmethodID, window: jmethodID, session: String, graphics: i32) {
        let hook = GraphicsHook::ALL.into_iter().find(|hook| i32::from(hook.class()) == graphics);
        let _ = SCREENS.set(Screens {
            session,
            hook,
            announced: Mutex::default(),
            class: class as usize,
            screen: screen as usize,
            window: window as usize,
        });
        if let Err(error) = SurfaceInstallation::install() {
            Logcat::info(&format!("surface hooks failed to install: {error:?}"));
        }
    }

    unsafe fn from_surface(env: *mut JNIEnv, surface: jobject, mut next: NativeWindowFromSurfaceContext<'_>) -> *mut ANativeWindow {
        let substitute = SCREENS.get().and_then(|screens| unsafe { screens.substitute(env, surface) }.map(|found| (screens, found)));
        let window = polymer_hook::next!(next, env, substitute.map_or(surface, |(_, (_, window))| window));
        let (width, height) = unsafe { (ndk_sys::ANativeWindow_getWidth(window), ndk_sys::ANativeWindow_getHeight(window)) };
        Logcat::info(&format!("ANativeWindow_fromSurface -> {window:?} {width}x{height}"));
        if let Some((screens, (index, substitute))) = substitute {
            unsafe { ((**env).DeleteLocalRef.unwrap())(env, substitute) };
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
        Logcat::info(&format!("refused setBuffersGeometry {width}x{height} {format}"));
        0
    }
}
