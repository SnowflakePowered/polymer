use jni::{
    jni_sig, jni_str,
    objects::{JObject, JValue},
};
use std::{
    error::Error,
    ffi::CString,
    io::{BufRead, BufReader},
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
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

    pub(crate) fn start(class: &str) -> Result<(), Box<dyn Error>> {
        let app = Self::app();
        let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) };
        vm.attach_current_thread(|env| -> jni::errors::Result<()> {
            let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr().cast()) };
            let intent = env.new_object(jni_str!("android/content/Intent"), jni_sig!("()V"), &[])?;
            let class = env.new_string(class)?;
            env.call_method(
                &intent,
                jni_str!("setClassName"),
                jni_sig!("(Landroid/content/Context;Ljava/lang/String;)Landroid/content/Intent;"),
                &[JValue::Object(&activity), JValue::Object(&class)],
            )?;
            env.call_method(
                &activity,
                jni_str!("startActivity"),
                jni_sig!("(Landroid/content/Intent;)V"),
                &[JValue::Object(&intent)],
            )?;
            env.call_method(&activity, jni_str!("finish"), jni_sig!("()V"), &[])?;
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
        let app = Self::app();
        let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) };
        let shown = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
            let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr().cast()) };
            let kind = env.new_string(kind)?;
            let name = match suggested_name {
                Some(name) => JObject::from(env.new_string(name)?),
                None => JObject::null(),
            };
            env.call_method(
                &activity,
                jni_str!("pick"),
                jni_sig!("(JLjava/lang/String;ZLjava/lang/String;)V"),
                &[
                    JValue::Long(request),
                    JValue::Object(&kind),
                    JValue::Bool(multiple as _),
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

    fn trust_platform_certificates(app: &AndroidApp) -> jni::errors::Result<()> {
        let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) };
        vm.attach_current_thread(|env| -> jni::errors::Result<()> {
            let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr().cast()) };
            let context = env
                .call_method(
                    &activity,
                    jni_str!("getApplicationContext"),
                    jni_sig!("()Landroid/content/Context;"),
                    &[],
                )?
                .l()?;
            rustls_platform_verifier::android::init_with_env(env, context)
        })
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
        let _ = KEYBOARD_WAKE.set(wake);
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
        events
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_shell_ShellActivity_textChanged(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
) {
    if let Some(wake) = KEYBOARD_WAKE.get() {
        let _ = wake.send_event(crate::app::UserEvent::WakeActors);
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
    if let Err(error) = Activity::trust_platform_certificates(&app) {
        eprintln!("polymer: platform certificates are unavailable: {error}");
    }
    let _ = APP.set(app);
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
