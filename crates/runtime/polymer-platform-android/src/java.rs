use jni::objects::{JIntArray, JObject, JObjectArray, JString, JValue};
use polymer_ipc::LocalSocketListener;
use polymer_jni::JavaClass;
use polymer_platform::{AndroidIntent, GuestLaunchRequest, ProcessExit};
use polymer_vfs_android::AndroidFilesystemHost;
use serde::Serialize;
use std::{
    io,
    path::{Path, PathBuf},
};

static LAUNCHER: JavaClass = JavaClass::new("gg.polymer.guest.GuestLauncher");

/// What `GuestLauncher.launch` starts a slot with.
#[derive(Serialize)]
struct Launch<'a> {
    session: &'a str,
    apk: &'a Path,
    #[serde(flatten)]
    intent: &'a AndroidIntent,
    endpoint: PathBuf,
    socket: PathBuf,
    ipc: PathBuf,
    hello: &'a Path,
    graphics: i32,
    scripts: Option<&'a Path>,
    #[serde(rename = "adoptPackageId")]
    adopt_package_id: bool,
    #[serde(rename = "bypassLicenseCheck")]
    bypass_license_check: bool,
}

/// Calls into `gg.polymer.guest.GuestLauncher`, which owns the slot's boot
/// record and the activity start.
pub(crate) struct Java;

impl Java {
    const REASON_UNKNOWN: i32 = 0;
    const REASON_EXIT_SELF: i32 = 1;
    const REASON_SIGNALED: i32 = 2;
    const REASON_CRASH_NATIVE: i32 = 5;
    const SIGKILL: i32 = 9;

    /// Starts the intent's activity in a new process for `slot`, which connects to `hello` once it runs.
    /// The guest announces its screens with the request's preferred graphics
    /// hook, on sockets in this process's IPC directory.
    pub(crate) fn launch(
        slot: i32,
        request: &GuestLaunchRequest,
        intent: &AndroidIntent,
        apk: &Path,
        endpoint: &polymer_vfs::FilesystemEndpoint,
        hello: &Path,
        scripts: Option<&Path>,
        adopt_package_id: bool,
        bypass_license_check: bool,
    ) -> io::Result<()> {
        let launch = serde_json::to_string(&Launch {
            session: &request.session,
            apk,
            intent,
            endpoint: AndroidFilesystemHost::root(endpoint),
            socket: AndroidFilesystemHost::socket(endpoint),
            ipc: LocalSocketListener::directory(),
            hello,
            graphics: request
                .hooks
                .graphics
                .first()
                .map_or(-1, |hook| i32::from(hook.class())),
            scripts,
            adopt_package_id,
            bypass_license_check,
        })?;
        LAUNCHER.with(|env, context, class| {
            let launch = env.new_string(launch)?;
            env.call_static_method(
                class,
                "launch",
                "(Landroid/content/Context;ILjava/lang/String;)V",
                &[
                    JValue::Object(context),
                    JValue::Int(slot),
                    JValue::Object(&launch),
                ],
            )?
            .v()
        })
    }

    /// Finishes the activities in `slot`, before its process is killed.
    pub(crate) fn finish(slot: i32) -> io::Result<()> {
        LAUNCHER.with(|env, context, class| {
            env.call_static_method(
                class,
                "finish",
                "(Landroid/content/Context;I)V",
                &[JValue::Object(context), JValue::Int(slot)],
            )?
            .v()
        })
    }

    /// The first of `packages` that is installed.
    pub(crate) fn installed(packages: &[String]) -> io::Result<Option<crate::InstalledPackage>> {
        LAUNCHER.with(|env, context, class| {
            let length = i32::try_from(packages.len()).expect("a plugin declares few packages");
            let names = env.new_object_array(length, "java/lang/String", JObject::null())?;
            for (index, name) in (0..).zip(packages) {
                let name = env.new_string(name)?;
                env.set_object_array_element(&names, index, &name)?;
                env.delete_local_ref(name)?;
            }
            let found = env
                .call_static_method(
                    class,
                    "installed",
                    "(Landroid/content/Context;[Ljava/lang/String;)[Ljava/lang/String;",
                    &[JValue::Object(context), JValue::Object(&names)],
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
        LAUNCHER.with(|env, context, class| {
            let record = env
                .call_static_method(
                    class,
                    "exit",
                    "(Landroid/content/Context;I)[I",
                    &[JValue::Object(context), JValue::Int(pid)],
                )?
                .l()?;
            if record.is_null() {
                return Ok(None);
            }
            let mut values = [0; 2];
            env.get_int_array_region(JIntArray::from(record), 0, &mut values)?;
            Ok(match values {
                [Self::REASON_EXIT_SELF, status] => Some(ProcessExit::Exited {
                    code: status as u32,
                }),
                [Self::REASON_UNKNOWN, _]
                | [Self::REASON_SIGNALED | Self::REASON_CRASH_NATIVE, 0] => None,
                [Self::REASON_SIGNALED | Self::REASON_CRASH_NATIVE, signal] => {
                    Some(ProcessExit::Signaled { signal })
                }
                _ => Some(ProcessExit::Signaled {
                    signal: Self::SIGKILL,
                }),
            })
        })
    }
}
