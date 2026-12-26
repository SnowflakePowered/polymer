use jni::objects::{JByteArray, JIntArray, JObject, JValue};
use ndk::native_window::NativeWindow;
use polymer_jni::JavaClass;
use std::io;

static SCREENS: JavaClass = JavaClass::new("gg.polymer.frontend.guest.GuestScreens");

/// Calls into `gg.polymer.frontend.guest.GuestScreens`, which holds each session's
/// screens until its guest asks for them.
pub(crate) struct Java;

impl Java {
    pub(crate) fn display_size() -> io::Result<(i32, i32)> {
        SCREENS.with(|env, context, class| {
            let size = env
                .call_static_method(
                    class,
                    "size",
                    "(Landroid/content/Context;)[I",
                    &[JValue::Object(context)],
                )?
                .l()?;
            let mut values = [0; 2];
            env.get_int_array_region(JIntArray::from(size), 0, &mut values)?;
            Ok((values[0], values[1]))
        })
    }

    pub(crate) fn publish(session: &str, index: u32, window: &NativeWindow) -> io::Result<()> {
        SCREENS.with(|env, _, class| {
            let session = env.new_string(session)?;
            // SAFETY: `env` is attached to this thread.
            let surface = unsafe { window.to_surface(env.get_raw()) };
            if surface.is_null() {
                return Err(jni::errors::Error::NullPtr("the window has no Surface"));
            }
            // SAFETY: `surface` is a local reference `to_surface` returned.
            let surface = unsafe { JObject::from_raw(surface.cast()) };
            env.call_static_method(
                class,
                "publish",
                "(Ljava/lang/String;ILandroid/view/Surface;)V",
                &[
                    JValue::Object(&session),
                    JValue::Int(index as i32),
                    JValue::Object(&surface),
                ],
            )?;
            Ok(())
        })
    }

    /// The buffer's pixels as RGBA rows, or `None` when Android cannot wrap
    /// its format in a bitmap.
    pub(crate) fn snapshot(buffer: *mut ndk_sys::AHardwareBuffer) -> io::Result<Option<Vec<u8>>> {
        SCREENS.with(|env, _, class| {
            // SAFETY: `env` is attached to this thread and the caller holds the buffer.
            let buffer =
                unsafe { ndk_sys::AHardwareBuffer_toHardwareBuffer(env.get_raw().cast(), buffer) };
            if buffer.is_null() {
                return Err(jni::errors::Error::NullPtr(
                    "the buffer has no HardwareBuffer",
                ));
            }
            // SAFETY: `buffer` is a local reference `AHardwareBuffer_toHardwareBuffer` returned.
            let buffer = unsafe { JObject::from_raw(buffer.cast()) };
            let pixels = env
                .call_static_method(
                    class,
                    "snapshot",
                    "(Landroid/hardware/HardwareBuffer;)[B",
                    &[JValue::Object(&buffer)],
                )?
                .l()?;
            if pixels.is_null() {
                return Ok(None);
            }
            Ok(Some(env.convert_byte_array(JByteArray::from(pixels))?))
        })
    }

    pub(crate) fn withdraw(session: &str, index: u32) -> io::Result<()> {
        SCREENS.with(|env, _, class| {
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
