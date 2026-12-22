use jni::{
    AttachGuard, JNIEnv, JavaVM,
    objects::{JClass, JIntArray, JObject, JObjectArray, JString, JValue},
};
use polymer_ipc::LocalSocketListener;
use polymer_platform::{AndroidIntent, GuestLaunchRequest, ProcessExit};
use polymer_vfs_android::AndroidFilesystemHost;
use std::{
    io,
    path::{Path, PathBuf},
};

/// Calls into `gg.polymer.guest.GuestLauncher`, which owns the slot's boot
/// record and the activity start.
pub(crate) struct Java;

impl Java {
    const REASON_UNKNOWN: i32 = 0;
    const REASON_EXIT_SELF: i32 = 1;
    const REASON_SIGNALED: i32 = 2;
    const REASON_CRASH_NATIVE: i32 = 5;
    const SIGKILL: i32 = 9;

    fn error(error: jni::errors::Error) -> io::Error {
        io::Error::other(error.to_string())
    }

    fn with<T>(call: impl FnOnce(&mut JNIEnv, &JObject, JClass) -> jni::errors::Result<T>) -> io::Result<T> {
        let context = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(context.vm().cast()) }.map_err(Self::error)?;
        let mut env: AttachGuard = vm.attach_current_thread().map_err(Self::error)?;
        let application = unsafe { JObject::from_raw(context.context().cast()) };
        let result = Self::launcher(&mut env, &application).and_then(|class| call(&mut env, &application, class));
        if result.is_err() && env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        result.map_err(Self::error)
    }

    fn launcher<'local>(env: &mut JNIEnv<'local>, application: &JObject) -> jni::errors::Result<JClass<'local>> {
        let loader = env.call_method(application, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
        let name = env.new_string("gg.polymer.guest.GuestLauncher")?;
        let class = env
            .call_method(loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?
            .l()?;
        Ok(JClass::from(class))
    }

    /// Starts the intent's activity in `slot`, returning whether the slot's
    /// process was restarted for it.
    /// The guest announces its screens with the request's preferred graphics
    /// hook, on sockets in this process's IPC directory.
    pub(crate) fn launch(
        slot: i32,
        request: &GuestLaunchRequest,
        intent: &AndroidIntent,
        apk: &Path,
        endpoint: &polymer_vfs::FilesystemEndpoint,
        scripts: Option<&Path>,
    ) -> io::Result<bool> {
        let extras = serde_json::to_string(&intent.extras)?;
        let graphics = request.hooks.graphics.first().map_or(-1, |hook| i32::from(hook.class()));
        Self::with(|env, application, class| {
            let session = env.new_string(&request.session)?;
            let apk = env.new_string(apk.to_string_lossy())?;
            let activity = env.new_string(&intent.activity)?;
            let action = match &intent.action {
                Some(action) => JObject::from(env.new_string(action)?),
                None => JObject::null(),
            };
            let data = match &intent.data {
                Some(data) => JObject::from(env.new_string(data)?),
                None => JObject::null(),
            };
            let extras = env.new_string(&extras)?;
            let socket = env.new_string(AndroidFilesystemHost::socket(endpoint).to_string_lossy())?;
            let endpoint = env.new_string(AndroidFilesystemHost::root(endpoint).to_string_lossy())?;
            let ipc = env.new_string(LocalSocketListener::directory().to_string_lossy())?;
            let scripts = match scripts {
                Some(scripts) => JObject::from(env.new_string(scripts.to_string_lossy())?),
                None => JObject::null(),
            };
            env.call_static_method(
                class,
                "launch",
                "(Landroid/content/Context;ILjava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)Z",
                &[
                    JValue::Object(application),
                    JValue::Int(slot),
                    JValue::Object(&session),
                    JValue::Object(&apk),
                    JValue::Object(&activity),
                    JValue::Object(&action),
                    JValue::Object(&data),
                    JValue::Object(&extras),
                    JValue::Object(&endpoint),
                    JValue::Object(&socket),
                    JValue::Object(&ipc),
                    JValue::Int(graphics),
                    JValue::Object(&scripts),
                ],
            )?
            .z()
        })
    }

    /// The first of `packages` that is installed.
    pub(crate) fn installed(packages: &[String]) -> io::Result<Option<crate::InstalledPackage>> {
        Self::with(|env, application, class| {
            let length = i32::try_from(packages.len()).expect("a plugin declares few packages");
            let names = env.new_object_array(length, "java/lang/String", JObject::null())?;
            for (index, name) in (0..).zip(packages) {
                let name = env.new_string(name)?;
                env.set_object_array_element(&names, index, name)?;
            }
            let found = env
                .call_static_method(
                    class,
                    "installed",
                    "(Landroid/content/Context;[Ljava/lang/String;)[Ljava/lang/String;",
                    &[JValue::Object(application), JValue::Object(&names)],
                )?
                .l()?;
            if found.is_null() {
                return Ok(None);
            }
            let found = JObjectArray::from(found);
            let mut text = |index| -> jni::errors::Result<String> {
                let value = JString::from(env.get_object_array_element(&found, index)?);
                Ok(env.get_string(&value)?.into())
            };
            Ok(Some(crate::InstalledPackage {
                name: text(0)?,
                version: text(1)?,
                apk: PathBuf::from(text(2)?),
            }))
        })
    }

    /// Android's record of how `pid` ended, once the system has written it:
    /// the record first appears without a reason or signal. A process the
    /// system stopped for its own reasons was killed.
    pub(crate) fn exit(pid: i32) -> io::Result<Option<ProcessExit>> {
        Self::with(|env, application, class| {
            let record = env
                .call_static_method(
                    class,
                    "exit",
                    "(Landroid/content/Context;I)[I",
                    &[JValue::Object(application), JValue::Int(pid)],
                )?
                .l()?;
            if record.is_null() {
                return Ok(None);
            }
            let mut values = [0; 2];
            env.get_int_array_region(JIntArray::from(record), 0, &mut values)?;
            Ok(match values {
                [Self::REASON_EXIT_SELF, status] => Some(ProcessExit::Exited { code: status as u32 }),
                [Self::REASON_UNKNOWN, _] | [Self::REASON_SIGNALED | Self::REASON_CRASH_NATIVE, 0] => None,
                [Self::REASON_SIGNALED | Self::REASON_CRASH_NATIVE, signal] => Some(ProcessExit::Signaled { signal }),
                _ => Some(ProcessExit::Signaled { signal: Self::SIGKILL }),
            })
        })
    }
}
