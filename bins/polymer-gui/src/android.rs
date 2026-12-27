use crate::app::UserEvent;
use jni::{
    JNIEnv,
    objects::{JClass, JObject, JObjectArray, JString, JValue},
    sys::jint,
};
use polymer_composition::ShellWindowEvent;
use polymer_jni::Jvm;
use std::{
    error::Error,
    ffi::CString,
    io::{self, BufRead, BufReader},
    path::{Path, PathBuf},
    sync::OnceLock,
    thread::JoinHandle,
    time::{Duration, Instant},
};
use winit::{event_loop::EventLoopProxy, platform::android::activity::AndroidApp};

static APP: OnceLock<AndroidApp> = OnceLock::new();
/// This process's runtime directory, made when the process first sets it up.
static RUNTIME: OnceLock<Option<PathBuf>> = OnceLock::new();
/// The activity to start once this process has returned from `main` and released its storage.
static NEXT: OnceLock<&'static str> = OnceLock::new();
/// The picker the shell shows, which replacing cancels.
static PICK: parking_lot::Mutex<Option<tokio::sync::oneshot::Sender<Vec<String>>>> =
    parking_lot::Mutex::new(None);
static WAKE: OnceLock<EventLoopProxy<UserEvent>> = OnceLock::new();

pub(crate) struct Activity;

impl Activity {
    pub(crate) const SHELL: &str = "gg.polymer.frontend.shell.ShellActivity";
    const PICKER: &str = "gg.polymer.frontend.shell.ThemePickerActivity";

    /// This process's directory under `cache/runtime`, named by its PID, for its sockets, shared memory,
    /// VFS endpoints and temporary files. Android kills processes without running destructors, so setting
    /// it up removes the directories of processes that are gone; the shell and the picker each have one.
    fn runtime_directory(cache: &Path) -> Option<&'static Path> {
        RUNTIME
            .get_or_init(|| {
                let parent = std::fs::canonicalize(cache).ok()?.join("runtime");
                for entry in std::fs::read_dir(&parent).into_iter().flatten().flatten() {
                    let running = entry.file_name().to_str().is_some_and(|name| {
                        name.parse::<u32>().is_ok() && Path::new("/proc").join(name).exists()
                    });
                    if !running && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                        let _ = std::fs::remove_dir_all(entry.path());
                    } else if !running {
                        let _ = std::fs::remove_file(entry.path());
                    }
                }
                let runtime = parent.join(std::process::id().to_string());
                std::fs::create_dir_all(&runtime).ok()?;
                Some(runtime)
            })
            .as_deref()
    }

    fn configure_directories() -> io::Result<()> {
        let internal = Self::app().internal_data_path().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Android internal storage is unavailable",
            )
        })?;
        let shared = Self::with_env(|env, _| {
            let directory = env
                .call_static_method(
                    "android/os/Environment",
                    "getExternalStorageDirectory",
                    "()Ljava/io/File;",
                    &[],
                )?
                .l()?;
            let path = env
                .call_method(directory, "getAbsolutePath", "()Ljava/lang/String;", &[])?
                .l()?;
            let path: String = env.get_string(&JString::from(path))?.into();
            Ok(PathBuf::from(path).join("Polymer"))
        })?;
        std::fs::create_dir_all(&shared)?;
        unsafe {
            std::env::set_var("HOME", &shared);
            std::env::set_var("XDG_DATA_HOME", &shared);
            std::env::set_var("XDG_CACHE_HOME", internal.join(".cache"));
        }
        if let Some(runtime) = internal
            .parent()
            .and_then(|app| Self::runtime_directory(&app.join("cache")))
        {
            polymer_ipc::LocalSocketListener::set_directory(runtime.to_owned());
            unsafe {
                std::env::set_var("TMPDIR", &runtime);
                std::env::set_var(polymer_vfs::FilesystemEndpoint::DIRECTORY_ENV, runtime);
            }
        }
        std::env::set_current_dir(shared)
    }

    pub(crate) fn app() -> AndroidApp {
        APP.get().expect("android_main stores the activity").clone()
    }

    pub(crate) fn route(runtime: &tokio::runtime::Runtime) -> Option<Result<(), Box<dyn Error>>> {
        let process = std::fs::read_to_string("/proc/self/cmdline").unwrap_or_default();
        if process.trim_end_matches('\0').ends_with(":picker") {
            return Some((|| {
                let directories = polymer_library::Directories::discover()?;
                let plugins = crate::cli::ShellArguments::discover_plugins(&directories)?;
                crate::baseui::BaseUi::run(runtime, directories, plugins)
            })());
        }
        match Self::theme_saved(runtime) {
            Ok(true) => None,
            Ok(false) => Some(Self::start(Self::PICKER)),
            Err(error) => Some(Err(error)),
        }
    }

    fn theme_saved(runtime: &tokio::runtime::Runtime) -> Result<bool, Box<dyn Error>> {
        let directories = polymer_library::Directories::discover()?;
        let storage =
            runtime.block_on(polymer_deno::webstorage::LocalStorage::open(&directories))?;
        let theme = runtime.block_on(storage.get_item(crate::theme::STORAGE_KEY))?;
        Ok(theme.is_some_and(|theme| !theme.is_empty()))
    }

    /// Opens the shell once the picker has exited and released the storage and plugins
    /// the shell opens.
    pub(crate) fn start_shell_on_exit() {
        let _ = NEXT.set(Self::SHELL);
    }

    /// Runs `body` with this thread's JNI environment and the shell's activity, as [`Jvm::with`] does.
    pub(crate) fn with_env<T>(
        body: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>,
    ) -> io::Result<T> {
        Jvm::with(|env, _| {
            // SAFETY: the activity outlives the process's native code.
            let activity = unsafe { JObject::from_raw(Self::app().activity_as_ptr().cast()) };
            body(env, &activity)
        })
    }

    pub(crate) fn vibrate(pattern: &[i32]) -> bool {
        Self::with_env(|env, activity| {
            let timings = env.new_int_array(pattern.len() as i32)?;
            env.set_int_array_region(&timings, 0, pattern)?;
            env.call_method(activity, "vibrate", "([I)Z", &[JValue::Object(&timings)])?
                .z()
        })
        .unwrap_or(false)
    }

    /// Hands the event loop `event`, from a thread of Android's.
    fn wake(event: UserEvent) -> bool {
        WAKE.get()
            .is_some_and(|wake| wake.send_event(event).is_ok())
    }

    /// An intent for the app's activity `class`.
    pub(crate) fn intent<'local>(
        env: &mut JNIEnv<'local>,
        activity: &JObject,
        class: &str,
    ) -> jni::errors::Result<JObject<'local>> {
        let intent = env.new_object("android/content/Intent", "()V", &[])?;
        let class = env.new_string(class)?;
        env.call_method(
            &intent,
            "setClassName",
            "(Landroid/content/Context;Ljava/lang/String;)Landroid/content/Intent;",
            &[JValue::Object(activity), JValue::Object(&class)],
        )?;
        Ok(intent)
    }

    pub(crate) fn start(class: &str) -> Result<(), Box<dyn Error>> {
        Self::with_env(|env, activity| {
            let intent = Self::intent(env, activity, class)?;
            env.call_method(
                activity,
                "startActivity",
                "(Landroid/content/Intent;)V",
                &[JValue::Object(&intent)],
            )?;
            env.call_method(activity, "finish", "()V", &[])?;
            Ok(())
        })?;
        Ok(())
    }

    /// Shows the system picker and returns the paths the user picked, none when
    /// they cancel or another pick replaces this one. `kind` is `open`, `save` or `directory`.
    pub(crate) async fn pick(
        kind: &str,
        multiple: bool,
        suggested_name: Option<&str>,
    ) -> io::Result<Vec<String>> {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        *PICK.lock() = Some(sender);
        let shown = Self::with_env(|env, activity| {
            let kind = env.new_string(kind)?;
            let name = match suggested_name {
                Some(name) => JObject::from(env.new_string(name)?),
                None => JObject::null(),
            };
            env.call_method(
                activity,
                "pick",
                "(Ljava/lang/String;ZLjava/lang/String;)V",
                &[
                    JValue::Object(&kind),
                    JValue::Bool(multiple.into()),
                    JValue::Object(&name),
                ],
            )?;
            Ok(())
        });
        if let Err(error) = shown {
            PICK.lock().take();
            return Err(error);
        }
        Ok(receiver.await.unwrap_or_default())
    }

    /// Gives the TLS verifier the application context. The verifier is built on jni 0.22, so
    /// it takes the context through that version's environment.
    fn trust_platform_certificates() -> Result<(), Box<dyn Error>> {
        Jvm::with(|_, context| {
            let vm = Self::app().vm_as_ptr();
            // SAFETY: the VM is the process's, and the context the application's global reference.
            let vm = unsafe { platform_verifier_jni::JavaVM::from_raw(vm.cast()) };
            Ok(vm.attach_current_thread(|verifier| {
                let context = unsafe {
                    platform_verifier_jni::objects::JObject::from_raw(
                        verifier,
                        context.as_raw().cast(),
                    )
                };
                rustls_platform_verifier::android::init_with_env(verifier, context)
            }))
        })??;
        Ok(())
    }

    fn forward_output() -> std::io::Result<JoinHandle<()>> {
        let (reader, writer) = std::io::pipe()?;
        rustix::stdio::dup2_stdout(&writer)?;
        rustix::stdio::dup2_stderr(&writer)?;
        Ok(std::thread::spawn(move || {
            let tag = c"polymer";
            for line in BufReader::new(reader).lines().map_while(Result::ok) {
                let Ok(text) = CString::new(line) else {
                    continue;
                };
                unsafe {
                    android_log_sys::__android_log_write(
                        android_log_sys::LogPriority::INFO as _,
                        tag.as_ptr(),
                        text.as_ptr(),
                    );
                }
            }
        }))
    }

    /// Ends the process once forwarded output has reached the log, or after a second when a
    /// thread still holds the pipe open. Static destructors are skipped: GameActivity's text
    /// input deletes its JNI references with the main thread's environment.
    fn exit(output: Option<JoinHandle<()>>) -> ! {
        if let (Some(output), Ok(null)) = (output, std::fs::File::create("/dev/null"))
            && rustix::stdio::dup2_stdout(&null)
                .and(rustix::stdio::dup2_stderr(&null))
                .is_ok()
        {
            let deadline = Instant::now() + Duration::from_secs(1);
            while !output.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        unsafe { libc::_exit(0) }
    }
}

/// Carries the system keyboard's typing into the shell; winit drops
/// GameActivity's text events, and treats the wake they cause as spurious, so
/// the activity reports each change through `textChanged` to wake the loop.
/// GameActivity keeps what the keyboard typed in a buffer, in UTF-16 units,
/// which the keyboard edits as it pleases. Each turn compares the buffer with
/// the last one: text that left it is deleted from the focused field with
/// Backspace, text that arrived is committed, and the word the keyboard is
/// still composing shows as a preedit.
pub(crate) struct SystemKeyboard {
    committed: String,
    composing: String,
}

impl SystemKeyboard {
    pub(crate) fn new(wake: EventLoopProxy<UserEvent>) -> Self {
        let _ = WAKE.set(wake);
        Self {
            committed: String::new(),
            composing: String::new(),
        }
    }

    pub(crate) fn turn(&mut self) -> Vec<ShellWindowEvent> {
        use polymer_composition::ShellImeEvent;
        let state = Activity::app().text_input_state();
        let byte = |unit: usize| {
            state
                .text
                .char_indices()
                .scan(0, |units, (index, character)| {
                    let start = *units;
                    *units += character.len_utf16();
                    Some((start, index))
                })
                .find(|(start, _)| *start >= unit)
                .map_or(state.text.len(), |(_, index)| index)
        };
        let (start, end) =
            state
                .compose_region
                .map_or((state.text.len(), state.text.len()), |region| {
                    (
                        byte(region.start.min(region.end)),
                        byte(region.start.max(region.end)),
                    )
                });
        let composing = state.text[start..end].to_owned();
        let committed = [&state.text[..start], &state.text[end..]].concat();
        if committed == self.committed && composing == self.composing {
            return Vec::new();
        }
        let kept = self
            .committed
            .chars()
            .zip(committed.chars())
            .take_while(|(before, after)| before == after)
            .count();
        let removed = self.committed.chars().count() - kept;
        let added = committed.chars().skip(kept).collect::<String>();
        let backspace = |pressed| ShellWindowEvent::Keyboard {
            physical_key: Some("Backspace".to_owned()),
            logical_key: "Backspace".to_owned(),
            pressed,
            repeat: false,
        };
        let mut events = vec![ShellWindowEvent::Ime(ShellImeEvent::Preedit(
            String::new(),
            None,
        ))];
        events.extend((0..removed).flat_map(|_| [backspace(true), backspace(false)]));
        if !added.is_empty() {
            events.push(ShellWindowEvent::Ime(ShellImeEvent::Commit(added)));
        }
        if !composing.is_empty() {
            events.push(ShellWindowEvent::Ime(ShellImeEvent::Preedit(
                composing.clone(),
                Some((composing.len(), composing.len())),
            )));
        }
        self.committed = committed;
        self.composing = composing;
        events
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_shell_ShellActivity_textChanged(
    _env: JNIEnv,
    _class: JClass,
) {
    Activity::wake(UserEvent::WakeActors);
}

/// A touch on the session window, which the shell takes as it takes touches
/// on its own window.
#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_OverlayProvider_touched(
    _env: JNIEnv,
    _class: JClass,
    id: jint,
    x: f32,
    y: f32,
    action: jint,
) {
    use winit::event::TouchPhase;
    let phase = match action {
        0 | 5 => TouchPhase::Started,
        1 | 6 => TouchPhase::Ended,
        2 => TouchPhase::Moved,
        3 => TouchPhase::Cancelled,
        _ => return,
    };
    Activity::wake(UserEvent::SessionWindow(ShellWindowEvent::Touch {
        id: id as u64,
        x: f64::from(x),
        y: f64::from(y),
        phase,
    }));
}

/// The session window's new size, which the shell takes as its own while it
/// shows there.
#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_OverlayProvider_resized(
    _env: JNIEnv,
    _class: JClass,
    width: jint,
    height: jint,
) {
    polymer_composition_android::AndroidCompositor::set_session_size(
        width.max(0) as u32,
        height.max(0) as u32,
    );
    Activity::wake(UserEvent::SessionWindowChanged);
}

/// The paths the system picker returned, none when the user cancelled.
#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_shell_ShellActivity_picked<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    paths: JObjectArray<'local>,
) {
    let picked = (|| {
        let length = env.get_array_length(&paths)?;
        (0..length)
            .map(|index| {
                let path = JString::from(env.get_object_array_element(&paths, index)?);
                let text = env.get_string(&path).map(String::from);
                env.delete_local_ref(path)?;
                text
            })
            .collect::<jni::errors::Result<Vec<_>>>()
    })();
    let picked = picked.unwrap_or_else(|error| {
        tracing::error!(%error, "polymer: the picked paths could not be read");
        Vec::new()
    });
    if let Some(sender) = PICK.lock().take() {
        let _ = sender.send(picked);
    }
}

/// The session window's surface, or null once it is gone. Android destroys the
/// old one when this returns, so it waits a while for the shell to stop showing there.
#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_OverlayProvider_outputChanged<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    surface: JObject<'local>,
) {
    // SAFETY: `outputChanged` takes a Surface or null.
    let release = unsafe {
        polymer_composition_android::AndroidCompositor::set_session_surface(&env, &surface)
    };
    if Activity::wake(UserEvent::SessionWindowChanged) && !release.wait(Duration::from_secs(2)) {
        tracing::error!("polymer: the shell kept showing in the session window after it went away");
    }
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    let output = Activity::forward_output().ok();
    let _ = APP.set(app);
    if let Err(error) = Activity::configure_directories() {
        eprintln!("polymer: storage is unavailable: {error}");
        Activity::exit(output);
    }
    if let Err(error) = Activity::trust_platform_certificates() {
        eprintln!("polymer: platform certificates are unavailable: {error}");
    }
    if let Err(error) = crate::main() {
        eprintln!("polymer: {error}");
    }
    if let Some(next) = NEXT.get()
        && let Err(error) = Activity::start(next)
    {
        eprintln!("polymer: opening {next} failed: {error}");
    }
    Activity::exit(output);
}
