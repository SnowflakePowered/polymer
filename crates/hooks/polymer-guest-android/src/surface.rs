use crate::Logcat;
use jni_sys::{JNIEnv, jobject};
use ndk_sys::ANativeWindow;
use polymer_hook::android::ImportDetour;
use polymer_ipc::{LocalSocket, Message, StreamReady};
use polymer_protocol::{AdapterLuid, DmaBufLayout, ExternalImageKind, GraphicsHook, MAX_IMAGE_SLOTS, SurfaceId};
use std::{
    io,
    sync::{
        Once, OnceLock,
        atomic::{AtomicPtr, Ordering},
    },
};

pub(crate) struct Surface;

static SUBSTITUTE: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());
static SCREEN: OnceLock<Screen> = OnceLock::new();

/// The session screen the substitute window belongs to. Announcing it on the
/// session's capture socket offers it to the compositor, and the open
/// connection keeps it offered until this process exits.
struct Screen {
    session: String,
    hook: Option<GraphicsHook>,
    announced: Once,
}

impl Screen {
    fn announce(&'static self, width: i32, height: i32) {
        self.announced.call_once(|| {
            let Some(hook) = self.hook else {
                Logcat::info("no graphics hook to announce the screen with");
                return;
            };
            let spawned = std::thread::Builder::new().name("polymer-screen".to_owned()).spawn(move || {
                if let Err(error) = self.connect(hook, width as u32, height as u32) {
                    Logcat::info(&format!("screen announcement ended: {error}"));
                }
            });
            if let Err(error) = spawned {
                Logcat::info(&format!("screen announcement failed to start: {error}"));
            }
        });
    }

    fn connect(&self, hook: GraphicsHook, width: u32, height: u32) -> io::Result<()> {
        let mut socket = LocalSocket::connect(&self.session)?;
        let Message::Hello(_) = socket.receive()? else {
            return Err(io::Error::other("the capture socket did not greet"));
        };
        socket.send(Message::StreamReady(StreamReady {
            surface_id: SurfaceId::logical(0),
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
                Logcat::info(&format!("screen {width}x{height} accepted"));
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
    pub(crate) fn substitute(surface: jobject, session: String, graphics: i32) {
        let hook = GraphicsHook::ALL.into_iter().find(|hook| i32::from(hook.class()) == graphics);
        let _ = SCREEN.set(Screen {
            session,
            hook,
            announced: Once::new(),
        });
        SUBSTITUTE.store(surface.cast(), Ordering::Release);
        if let Err(error) = SurfaceInstallation::install() {
            Logcat::info(&format!("surface hooks failed to install: {error:?}"));
        }
    }

    unsafe fn from_surface(env: *mut JNIEnv, surface: jobject, mut next: NativeWindowFromSurfaceContext<'_>) -> *mut ANativeWindow {
        let substitute = SUBSTITUTE.load(Ordering::Acquire);
        let surface = if substitute.is_null() { surface } else { substitute.cast() };
        let window = polymer_hook::next!(next, env, surface);
        let (width, height) = unsafe { (ndk_sys::ANativeWindow_getWidth(window), ndk_sys::ANativeWindow_getHeight(window)) };
        Logcat::info(&format!("ANativeWindow_fromSurface -> {window:?} {width}x{height}"));
        if !substitute.is_null()
            && let Some(screen) = SCREEN.get()
        {
            screen.announce(width, height);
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
