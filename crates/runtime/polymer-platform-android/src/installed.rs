use crate::java::Java;
use jni::objects::JValue;
use polymer_jni::JavaClass;
use std::{io, path::PathBuf};

static SHELL: JavaClass = JavaClass::new("gg.polymer.frontend.shell.ShellActivity");

/// An emulator installed on the device, from a store or sideloaded.
pub struct InstalledPackage {
    pub name: String,
    pub version: String,
    /// The base APK; its splits and libraries are found from the package when it launches.
    pub apk: PathBuf,
}

impl InstalledPackage {
    /// The first of `packages` that is installed.
    pub fn find(packages: &[String]) -> io::Result<Option<Self>> {
        if packages.is_empty() {
            return Ok(None);
        }
        Java::installed(packages)
    }

    pub fn notify_missing(package: &str) -> io::Result<()> {
        SHELL.with(|env, _, class| {
            let package = env.new_string(package)?;
            env.call_static_method(
                class,
                "emulatorNotInstalled",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&package)],
            )?
            .v()
        })
    }
}
