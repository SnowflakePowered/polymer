//! A main-process stand-in for `polymer-runtime` until `polymer-gui` runs on
//! Android: it mounts a prepared filesystem and starts a guest through the
//! Android platform, as a library launch would. It shows the session's frames
//! as the compositor does, on a layer of the embedded session window.
#![cfg(target_os = "android")]

use jni::{
    JNIEnv,
    objects::{JClass, JObject, JString},
    sys::jstring,
};
use polymer_consumer_android::{Layer, Placement};
use polymer_ipc::input::host::InputIpcListener;
use polymer_platform::{AndroidIntent, Guest, GuestLaunchRequest, Hooks};
use polymer_protocol::{GraphicsHook, GuestInput};
use polymer_surface::{
    ConsumerPreference, SurfaceEvent, SurfaceInputSink, SurfaceManager, SurfaceOffer, TrackedSurfaceConfig, TrackedSurfaceId,
};
use polymer_platform_android::GuestPlatform;
use polymer_vfs::{
    FilesystemHost, FilesystemPlan, HostDirectoryFactory, HostFileFactory, MountedFilesystem, Permissions, Resource,
    ResourceOrigin, TempDirectoryFactory, VfsPathBuf,
};
use polymer_vfs_android::AndroidFilesystemHost;
use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

struct Session {
    guest: Box<dyn Guest>,
    surfaces: Arc<SurfaceManager>,
    _filesystem: MountedFilesystem,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.surfaces.shutdown();
    }
}

/// Writes `tracing` output to logcat, one record per write.
struct Logcat;

impl io::Write for Logcat {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let line = std::ffi::CString::new(String::from_utf8_lossy(bytes).trim_end()).unwrap_or_default();
        unsafe { __android_log_write(4, c"polymer".as_ptr(), line.as_ptr()) };
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct NoPointer;

impl SurfaceInputSink for NoPointer {
    fn send_input(&self, _input: GuestInput) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// Presents an accepted screen's frames on a layer of the embedded session
/// window, filling it.
struct Presenter;

impl Presenter {
    fn log(line: &str) {
        let line = std::ffi::CString::new(line).unwrap_or_default();
        unsafe { __android_log_write(4, c"polymer".as_ptr(), line.as_ptr()) };
    }

    fn output() -> io::Result<ndk::native_window::NativeWindow> {
        let context = ndk_context::android_context();
        let vm = unsafe { jni::JavaVM::from_raw(context.vm().cast()) }.map_err(io::Error::other)?;
        let mut env = vm.attach_current_thread().map_err(io::Error::other)?;
        let application = unsafe { JObject::from_raw(context.context().cast()) };
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let surface = (|| {
                let loader = env.call_method(&application, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
                let name = env.new_string("gg.polymer.OverlayProvider")?;
                let class = env
                    .call_method(loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[(&name).into()])?
                    .l()?;
                env.call_static_method(JClass::from(class), "output", "()Landroid/view/Surface;", &[])?.l()
            })()
            .map_err(io::Error::other)?;
            if !surface.is_null() {
                // SAFETY: `env` is attached and `surface` is a live Surface.
                return unsafe { ndk::native_window::NativeWindow::from_surface(env.get_raw().cast(), surface.as_raw().cast()) }
                    .ok_or_else(|| io::Error::other("the session window has no native window"));
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "the session window never appeared"));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn present(offer: SurfaceOffer) -> io::Result<()> {
        let stream = offer.image_stream().ok_or_else(|| io::Error::other("the offer has no image stream"))?;
        let surface = offer.accept().map_err(io::Error::other)?;
        let mut frames = surface.subscribe_frames();
        let window = Self::output()?;
        // SAFETY: `window` stays alive for the layer's lifetime.
        let layer = unsafe { Layer::new(window.ptr(), c"polymer-guest0")? };
        let (width, height) = stream.size()?;
        layer.place(Some(Placement {
            source: [0, 0, width as i32, height as i32],
            destination: [0, 0, window.width(), window.height()],
            transform: 0,
            alpha: 1.0,
            z_order: 1,
        }));
        let (mut presented, mut since) = (0, Instant::now());
        loop {
            match frames.next_frame_timeout(Duration::from_secs(1)) {
                Ok(Some(_)) => {
                    if let Some(frame) = stream.take() {
                        layer.present(frame)?;
                        presented += 1;
                    }
                }
                Ok(None) => {}
                Err(_) => return Ok(()),
            }
            if since.elapsed() >= Duration::from_secs(1) {
                Self::log(&format!("{:.1} frames/s presented", f64::from(presented) / since.elapsed().as_secs_f64()));
                (presented, since) = (0, Instant::now());
            }
        }
    }

    fn start(events: polymer_surface::SurfaceEventReceiver) {
        std::thread::spawn(move || {
            while let Ok(event) = events.recv() {
                if let SurfaceEvent::Offered(offer) = event {
                    std::thread::spawn(move || {
                        if let Err(error) = Self::present(offer) {
                            Self::log(&format!("presenting failed: {error}"));
                        }
                    });
                }
            }
        });
    }
}

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(priority: i32, tag: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32;
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

struct Harness {
    data: PathBuf,
}

static HUB: std::sync::OnceLock<polymer_input::InputHub> = std::sync::OnceLock::new();

impl Harness {
    fn initialize(env: &JNIEnv, context: &JObject) -> io::Result<()> {
        let _ = tracing_subscriber::fmt().with_writer(|| Logcat).with_ansi(false).try_init();
        std::panic::set_hook(Box::new(|info| {
            let line = std::ffi::CString::new(info.to_string()).unwrap_or_default();
            unsafe { __android_log_write(6, c"polymer".as_ptr(), line.as_ptr()) };
        }));
        let global = env.new_global_ref(context).map_err(io::Error::other)?;
        let vm = env.get_java_vm().map_err(io::Error::other)?;
        unsafe { ndk_context::initialize_android_context(vm.get_java_vm_pointer().cast(), global.as_obj().as_raw().cast()) };
        std::mem::forget(global);
        Ok(())
    }

    fn tree(path: &Path, writable: bool) -> Arc<Resource<dyn polymer_vfs::Volume>> {
        let permissions = match writable {
            true => Permissions::ALL,
            false => Permissions::READ_EXECUTE,
        };
        Arc::new(Resource::new(
            Arc::new(HostDirectoryFactory::new(path.to_owned(), writable)),
            permissions,
            ResourceOrigin::Scratch,
        ))
    }

    fn filesystem(&self, apk: &Path, games: &Path, identity: &str) -> io::Result<MountedFilesystem> {
        let backing = self.data.join("files/guest-data").join(identity);
        for directory in ["data", "external"] {
            std::fs::create_dir_all(backing.join(directory))?;
        }
        let mut plan = FilesystemPlan::default();
        plan.mount_tree(
            VfsPathBuf::root(),
            Arc::new(Resource::new(Arc::new(TempDirectoryFactory::new()), Permissions::ALL, ResourceOrigin::Scratch)),
            Permissions::ALL,
        );
        plan.mount_file(
            VfsPathBuf::new("/emulator.apk").map_err(io::Error::other)?,
            Arc::new(Resource::new(
                Arc::new(HostFileFactory::new(apk.to_owned(), false)),
                Permissions::READ | Permissions::EXECUTE,
                ResourceOrigin::Cache("emulator".to_owned()),
            )),
            Permissions::READ | Permissions::EXECUTE,
        );
        plan.mount_tree(VfsPathBuf::new("/games").map_err(io::Error::other)?, Self::tree(games, false), Permissions::READ_EXECUTE);
        for (at, directory) in [("/android/data", "data"), ("/android/external", "external")] {
            plan.mount_tree(
                VfsPathBuf::new(at).map_err(io::Error::other)?,
                Self::tree(&backing.join(directory), true),
                Permissions::ALL,
            );
        }
        let filesystem = Arc::new(plan.seal().map_err(io::Error::other)?);
        let host = AndroidFilesystemHost;
        host.mount(host.allocate_endpoint(), filesystem).map_err(io::Error::other)
    }

    fn launch(&self, apk: &Path, games: &Path, identity: &str, intent: &str) -> io::Result<String> {
        if let Some(mut previous) = SESSION.lock().expect("session is never poisoned").take() {
            let _ = previous.guest.terminate_tree_and_wait();
        }
        let filesystem = self.filesystem(apk, games, identity)?;
        let root = AndroidFilesystemHost::root(filesystem.endpoint());
        let intent: AndroidIntent =
            serde_json::from_str(&intent.replace("${root}", &root.to_string_lossy())).map_err(io::Error::other)?;
        let session = format!("harness-{}", std::process::id());
        let request = GuestLaunchRequest {
            session: session.clone(),
            executable: VfsPathBuf::new("/emulator.apk").map_err(io::Error::other)?,
            arguments: Vec::new(),
            environment: Vec::new(),
            working_directory: None,
            artifact_root: self.data.clone(),
            hooks: Hooks {
                graphics: vec![GraphicsHook::OpenGl],
                input: Vec::new(),
                scripts: Vec::new(),
            },
            isolate: false,
            render_configuration: Default::default(),
            intent: Some(intent),
        };
        let hub = HUB.get_or_init(|| {
            let hub = polymer_input::InputHub::new(polymer_input::AssignmentPolicy::default());
            let _ = hub.register_backend(polymer_input_android::AndroidInputBackend::shared());
            hub
        });
        let input = InputIpcListener::bind(&session)?;
        input.attach(hub);
        input.set_forwarding(true, hub);
        let (events, received) = crossfire::mpmc::unbounded_blocking();
        let sink: Weak<dyn SurfaceInputSink> = Weak::<NoPointer>::new();
        let screen = TrackedSurfaceConfig {
            id: TrackedSurfaceId(0),
            render_target_index: 0,
            window_pattern: None,
            rotation: 0,
        };
        let surfaces = Arc::new(SurfaceManager::new(&request.hooks.graphics, vec![screen], 0, sink, events));
        surfaces.start_capture(&session, ConsumerPreference::Vulkan, None)?;
        Presenter::start(received);
        let guest = GuestPlatform::launch(&request, &filesystem, input)?;
        let exit = guest.subscribe_exit()?;
        let pid = guest.id().0;
        std::thread::spawn(move || {
            let status = exit.recv();
            let line = std::ffi::CString::new(format!("guest {pid} exited: {status:?}")).unwrap_or_default();
            unsafe { __android_log_write(4, c"polymer".as_ptr(), line.as_ptr()) };
            SESSION.lock().expect("session is never poisoned").take();
        });
        *SESSION.lock().expect("session is never poisoned") = Some(Session {
            guest,
            surfaces,
            _filesystem: filesystem,
        });
        Ok(format!("guest {pid} at {}", root.display()))
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_PolymerActivity_launch(
    mut env: JNIEnv,
    _class: JClass,
    context: JObject,
    data: JString,
    apk: JString,
    games: JString,
    identity: JString,
    intent: JString,
) -> jstring {
    let mut text = |value: &JString| -> String { env.get_string(value).map(Into::into).unwrap_or_default() };
    let (data, apk, games, identity, intent) = (text(&data), text(&apk), text(&games), text(&identity), text(&intent));
    let harness = Harness { data: PathBuf::from(data) };
    let result = Harness::initialize(&env, &context)
        .and_then(|()| harness.launch(Path::new(&apk), Path::new(&games), &identity, &intent))
        .unwrap_or_else(|error| format!("launch failed: {error}"));
    env.new_string(result).map_or(std::ptr::null_mut(), JString::into_raw)
}
