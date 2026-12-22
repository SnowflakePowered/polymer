use jni::{
    JNIEnv, JavaVM,
    objects::{JByteArray, JClass, JIntArray, JObject, JValue},
};
use ndk::native_window::NativeWindow;
use std::io;

/// Calls into `gg.polymer.guest.GuestScreens`, which holds each session's
/// screens until its guest asks for them.
pub(crate) struct Java;

impl Java {
    fn with<T>(call: impl FnOnce(&mut JNIEnv, &JObject, &JClass) -> jni::errors::Result<T>) -> io::Result<T> {
        let context = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(context.vm().cast()) }.map_err(io::Error::other)?;
        let mut env = vm.attach_current_thread().map_err(io::Error::other)?;
        let application = unsafe { JObject::from_raw(context.context().cast()) };
        let result = (|| {
            let loader = env.call_method(&application, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
            let name = env.new_string("gg.polymer.guest.GuestScreens")?;
            let class = env
                .call_method(loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?
                .l()?;
            call(&mut env, &application, &JClass::from(class))
        })();
        if result.is_err() && env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        result.map_err(io::Error::other)
    }

    pub(crate) fn display_size() -> io::Result<(i32, i32)> {
        Self::with(|env, application, class| {
            let size = env
                .call_static_method(class, "size", "(Landroid/content/Context;)[I", &[JValue::Object(application)])?
                .l()?;
            let mut values = [0; 2];
            env.get_int_array_region(JIntArray::from(size), 0, &mut values)?;
            Ok((values[0], values[1]))
        })
    }

    pub(crate) fn publish(session: &str, index: u32, window: &NativeWindow) -> io::Result<()> {
        Self::with(|env, _, class| {
            let session = env.new_string(session)?;
            // SAFETY: `env` is attached to this thread.
            let surface = unsafe { JObject::from_raw(window.to_surface(env.get_raw()).cast()) };
            env.call_static_method(
                class,
                "publish",
                "(Ljava/lang/String;ILandroid/view/Surface;)V",
                &[JValue::Object(&session), JValue::Int(index as i32), JValue::Object(&surface)],
            )?;
            Ok(())
        })
    }

    /// The buffer's pixels as RGBA rows, or `None` when Android cannot wrap
    /// its format in a bitmap.
    pub(crate) fn snapshot(buffer: *mut ndk_sys::AHardwareBuffer) -> io::Result<Option<Vec<u8>>> {
        Self::with(|env, _, class| {
            // SAFETY: `env` is attached to this thread and the caller holds the buffer.
            let buffer = unsafe { JObject::from_raw(ndk_sys::AHardwareBuffer_toHardwareBuffer(env.get_raw().cast(), buffer).cast()) };
            let pixels = env
                .call_static_method(class, "snapshot", "(Landroid/hardware/HardwareBuffer;)[B", &[JValue::Object(&buffer)])?
                .l()?;
            if pixels.is_null() {
                return Ok(None);
            }
            Ok(Some(env.convert_byte_array(JByteArray::from(pixels))?))
        })
    }

    pub(crate) fn withdraw(session: &str, index: u32) -> io::Result<()> {
        Self::with(|env, _, class| {
            let session = env.new_string(session)?;
            env.call_static_method(
                class,
                "withdraw",
                "(Ljava/lang/String;I)V",
                &[JValue::Object(&session), JValue::Int(index as i32)],
            )?;
            Ok(())
        })
    }
}
