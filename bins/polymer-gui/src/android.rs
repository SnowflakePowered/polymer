use jni::{
    JNIEnv, JavaVM,
    objects::{JClass, JObject, JString, JValue},
};
use std::{
    error::Error,
    ffi::CString,
    io::{BufRead, BufReader},
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicI64, Ordering},
    },
    thread::JoinHandle,
};
use winit::platform::android::activity::AndroidApp;

static APP: OnceLock<AndroidApp> = OnceLock::new();
static PICK_THEME: AtomicBool = AtomicBool::new(false);
static PICKS: parking_lot::Mutex<Vec<(i64, tokio::sync::oneshot::Sender<Vec<String>>)>> =
    parking_lot::Mutex::new(Vec::new());
static NEXT_PICK: AtomicI64 = AtomicI64::new(0);
static SESSION_EVENTS: parking_lot::Mutex<Vec<polymer_composition::ShellWindowEvent>> = parking_lot::Mutex::new(Vec::new());
static WAKE: OnceLock<winit::event_loop::EventLoopProxy<crate::app::UserEvent>> =
    OnceLock::new();

pub(crate) struct Activity;

impl Activity {
    pub(crate) const SHELL: &str = "gg.polymer.shell.ShellActivity";
    const PICKER: &str = "gg.polymer.shell.ThemePickerActivity";

    pub(crate) fn app() -> AndroidApp {
        APP.get().expect("android_main stores the activity").clone()
    }

    pub(crate) fn route(
        runtime: &tokio::runtime::Runtime,
    ) -> Option<Result<(), Box<dyn Error>>> {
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

    /// Opens the theme picker once the shell has exited and released the
    /// storage the picker writes the choice to.
    pub(crate) fn pick_theme_on_exit() {
        PICK_THEME.store(true, Ordering::Release);
    }

    /// Runs `body` with this thread's JNI environment and the shell's activity.
    pub(crate) fn with_env<T>(
        body: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>,
    ) -> jni::errors::Result<T> {
        let app = Self::app();
        // SAFETY: the activity's VM and activity outlive the process's native code.
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
        let mut env = vm.attach_current_thread()?;
        let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
        body(&mut env, &activity)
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
    /// they cancel. `kind` is `open`, `save` or `directory`.
    pub(crate) async fn pick(
        kind: &str,
        multiple: bool,
        suggested_name: Option<&str>,
    ) -> jni::errors::Result<Vec<String>> {
        let request = NEXT_PICK.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = tokio::sync::oneshot::channel();
        PICKS.lock().push((request, sender));
        let shown = Self::with_env(|env, activity| {
            let kind = env.new_string(kind)?;
            let name = match suggested_name {
                Some(name) => JObject::from(env.new_string(name)?),
                None => JObject::null(),
            };
            env.call_method(
                activity,
                "pick",
                "(JLjava/lang/String;ZLjava/lang/String;)V",
                &[
                    JValue::Long(request),
                    JValue::Object(&kind),
                    JValue::Bool(multiple.into()),
                    JValue::Object(&name),
                ],
            )?;
            Ok(())
        });
        if let Err(error) = shown {
            PICKS.lock().retain(|(id, _)| *id != request);
            return Err(error);
        }
        Ok(receiver.await.unwrap_or_default())
    }

    /// Gives the TLS verifier the application context. The verifier is built on jni 0.22, so
    /// it takes the context through that version's environment.
    fn trust_platform_certificates() -> Result<(), Box<dyn Error>> {
        Self::with_env(|env, activity| {
            let context = env
                .call_method(activity, "getApplicationContext", "()Landroid/content/Context;", &[])?
                .l()?;
            let vm = Self::app().vm_as_ptr();
            // SAFETY: the VM is the activity's, and the context a live local reference on this thread.
            let vm = unsafe { platform_verifier_jni::JavaVM::from_raw(vm.cast()) };
            Ok(vm.attach_current_thread(|verifier| {
                let context = unsafe {
                    platform_verifier_jni::objects::JObject::from_raw(verifier, context.as_raw().cast())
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

    /// Ends the process once forwarded output has reached the log. Static
    /// destructors are skipped: GameActivity's text input deletes its JNI
    /// references with the main thread's environment.
    fn exit(output: Option<JoinHandle<()>>) -> ! {
        if let (Some(output), Ok(null)) = (output, std::fs::File::create("/dev/null")) {
            if rustix::stdio::dup2_stdout(&null).and(rustix::stdio::dup2_stderr(&null)).is_ok() {
                let _ = output.join();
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
    pub(crate) fn new(wake: winit::event_loop::EventLoopProxy<crate::app::UserEvent>) -> Self {
        let _ = WAKE.set(wake);
        Self {
            committed: String::new(),
            composing: String::new(),
        }
    }

    pub(crate) fn turn(&mut self) -> Vec<polymer_composition::ShellWindowEvent> {
        use polymer_composition::{ShellImeEvent, ShellWindowEvent};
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
        let (start, end) = state.compose_region.map_or((state.text.len(), state.text.len()), |region| {
            (byte(region.start.min(region.end)), byte(region.start.max(region.end)))
        });
        let composing = state.text[start..end].to_owned();
        let committed = [&state.text[..start], &state.text[end..]].concat();
        let session = std::mem::take(&mut *SESSION_EVENTS.lock());
        if committed == self.committed && composing == self.composing {
            return session;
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
        let mut events = vec![ShellWindowEvent::Ime(ShellImeEvent::Preedit(String::new(), None))];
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
        events.extend(session);
        events
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_shell_ShellActivity_textChanged(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
) {
    if let Some(wake) = WAKE.get() {
        let _ = wake.send_event(crate::app::UserEvent::WakeActors);
    }
}

/// A touch on the session window, which the shell takes as it takes touches
/// on its own window.
#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_OverlayProvider_touched(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    x: f32,
    y: f32,
    pressed: i32,
) {
    SESSION_EVENTS.lock().push(polymer_composition::ShellWindowEvent::Touch {
        x: f64::from(x),
        y: f64::from(y),
        pressed: match pressed {
            1 => Some(true),
            0 => Some(false),
            _ => None,
        },
    });
    if let Some(wake) = WAKE.get() {
        let _ = wake.send_event(crate::app::UserEvent::WakeActors);
    }
}

/// The session window's new size, which the shell takes as its own while it
/// shows there.
#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_OverlayProvider_resized(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    width: i32,
    height: i32,
) {
    SESSION_EVENTS.lock().push(polymer_composition::ShellWindowEvent::Resized {
        width: width as u32,
        height: height as u32,
    });
    if let Some(wake) = WAKE.get() {
        let _ = wake.send_event(crate::app::UserEvent::WakeActors);
    }
}

/// The paths the system picker returned for a request, separated by NUL.
#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_shell_ShellActivity_picked<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    request: i64,
    paths: JString<'local>,
) {
    let paths: String = env.get_string(&paths).map(Into::into).unwrap_or_default();
    let sender = {
        let mut picks = PICKS.lock();
        let index = picks.iter().position(|(id, _)| *id == request);
        index.map(|index| picks.swap_remove(index).1)
    };
    if let Some(sender) = sender {
        let _ = sender.send(paths.split('\0').filter(|path| !path.is_empty()).map(String::from).collect());
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_OverlayProvider_outputChanged(
    env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    surface: *mut std::ffi::c_void,
) {
    // SAFETY: the JVM passes this thread's environment and a Surface or null.
    let release = unsafe { polymer_composition_android::AndroidCompositor::set_session_surface(env, surface) };
    if let Some(wake) = WAKE.get()
        && wake.send_event(crate::app::UserEvent::SessionWindowChanged).is_ok()
    {
        release.wait();
    }
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    let output = Activity::forward_output().ok();
    if let Some(data) = app.internal_data_path() {
        unsafe {
            std::env::set_var("HOME", &data);
            std::env::set_var(polymer_ipc::LocalSocketListener::DIRECTORY_ENV, &data);
            if let Some(cache) = data.parent().and_then(|app| std::fs::canonicalize(app.join("cache")).ok()) {
                std::env::set_var("TMPDIR", &cache);
                std::env::set_var(polymer_vfs::FilesystemEndpoint::DIRECTORY_ENV, cache);
            }
        }
        let _ = std::env::set_current_dir(&data);
    }
    let _ = APP.set(app);
    if let Err(error) = Activity::trust_platform_certificates() {
        eprintln!("polymer: platform certificates are unavailable: {error}");
    }
    if let Err(error) = crate::main() {
        eprintln!("polymer: {error}");
    }
    if PICK_THEME.load(Ordering::Acquire)
        && let Err(error) = Activity::start(Activity::PICKER)
    {
        eprintln!("polymer: opening the theme picker failed: {error}");
    }
    Activity::exit(output);
}
