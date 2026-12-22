//! Calls from Polymer's native threads into the app's Kotlin code.
#![cfg(target_os = "android")]

pub use jni;
use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JClass, JObject, JString, JValue},
};
use std::{io, sync::OnceLock};

static VM: OnceLock<JavaVM> = OnceLock::new();

/// The process's VM and the context `ndk-context` holds for it.
pub struct Jvm;

impl Jvm {
    const FRAME: i32 = 32;

    /// Runs `call` with this thread attached to the VM and the context, in a local frame of its own. A Java
    /// exception `call` raises becomes its error, described by the exception.
    pub fn with<T>(
        call: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>,
    ) -> io::Result<T> {
        let context = ndk_context::android_context();
        let vm = match VM.get() {
            Some(vm) => vm,
            // SAFETY: `ndk-context` holds the process's VM.
            None => VM.get_or_init(|| {
                unsafe { JavaVM::from_raw(context.vm().cast()) }.expect("ndk-context holds a VM")
            }),
        };
        let mut env = vm
            .attach_current_thread_permanently()
            .map_err(io::Error::other)?;
        // SAFETY: `ndk-context` keeps the context alive for the process.
        let context = unsafe { JObject::from_raw(context.context().cast()) };
        env.with_local_frame(Self::FRAME, |env| -> jni::errors::Result<_> {
            Ok(call(env, &context)
                .map_err(|error| Self::exception(env).unwrap_or_else(|| error.to_string())))
        })
        .map_err(io::Error::other)?
        .map_err(io::Error::other)
    }

    /// Describes and clears the pending Java exception, if one is.
    pub fn exception(env: &mut JNIEnv) -> Option<String> {
        let throwable = env
            .exception_occurred()
            .ok()
            .filter(|throwable| !throwable.is_null())?;
        env.exception_clear().ok()?;
        let text = env
            .call_method(&throwable, "toString", "()Ljava/lang/String;", &[])
            .ok()?
            .l()
            .ok()?;
        env.get_string(&JString::from(text)).ok().map(String::from)
    }
}

/// One of the app's classes, loaded once through the app's class loader, which threads Polymer attached
/// itself cannot reach through their own.
pub struct JavaClass {
    name: &'static str,
    class: OnceLock<GlobalRef>,
}

impl JavaClass {
    pub const fn new(name: &'static str) -> Self {
        Self {
            name,
            class: OnceLock::new(),
        }
    }

    /// Runs `call` with the context and this class, as [`Jvm::with`] does.
    pub fn with<T>(
        &self,
        call: impl FnOnce(&mut JNIEnv, &JObject, &JClass) -> jni::errors::Result<T>,
    ) -> io::Result<T> {
        Jvm::with(|env, context| {
            let class = match self.class.get() {
                Some(class) => class,
                None => {
                    let loader = env
                        .call_method(context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
                        .l()?;
                    let name = env.new_string(self.name)?;
                    let class = env
                        .call_method(
                            loader,
                            "loadClass",
                            "(Ljava/lang/String;)Ljava/lang/Class;",
                            &[JValue::Object(&name)],
                        )?
                        .l()?;
                    let class = env.new_global_ref(class)?;
                    self.class.get_or_init(|| class)
                }
            };
            call(env, context, <&JClass>::from(class.as_obj()))
        })
    }
}
