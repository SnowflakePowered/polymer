use crate::AndroidInputBackend;
use jni::{
    JNIEnv, JavaVM,
    objects::{JClass, JFloatArray, JObject, JString, JValue},
    sys::jboolean,
};
use std::io;

/// `gg.polymer.input.Gamepads`, which watches `InputDevice`s and hands
/// Polymer's windows' gamepad events to the backend.
pub(crate) struct Gamepads;

impl Gamepads {
    fn call(method: &str, signature: &str, arguments: &[JValue]) -> io::Result<()> {
        let context = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(context.vm().cast()) }.map_err(io::Error::other)?;
        let mut env = vm.attach_current_thread().map_err(io::Error::other)?;
        let application = unsafe { JObject::from_raw(context.context().cast()) };
        let result = (|| {
            let loader = env.call_method(&application, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
            let name = env.new_string("gg.polymer.input.Gamepads")?;
            let class = env
                .call_method(loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?
                .l()?;
            let mut values = vec![JValue::Object(&application)];
            values.extend_from_slice(arguments);
            env.call_static_method(JClass::from(class), method, signature, &values)
        })();
        if result.is_err() && env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        result.map(drop).map_err(io::Error::other)
    }

    pub(crate) fn start() -> io::Result<()> {
        Self::call("start", "(Landroid/content/Context;)V", &[])
    }

    pub(crate) fn stop() -> io::Result<()> {
        Self::call("stop", "(Landroid/content/Context;)V", &[])
    }

    pub(crate) fn vibrate(device: i32, low: u16, high: u16, duration_ms: u32) -> io::Result<()> {
        Self::call(
            "vibrate",
            "(Landroid/content/Context;IIII)V",
            &[
                JValue::Int(device),
                JValue::Int(i32::from(low)),
                JValue::Int(i32::from(high)),
                JValue::Int(duration_ms.min(i32::MAX as u32) as i32),
            ],
        )
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_input_Gamepads_connected(
    mut env: JNIEnv,
    _class: JClass,
    device: i32,
    descriptor: JString,
    name: JString,
    vendor: i32,
    product: i32,
    vibrator: jboolean,
) {
    let (Ok(descriptor), Ok(name)) = (env.get_string(&descriptor), env.get_string(&name)) else {
        return;
    };
    AndroidInputBackend::shared().connected(device, &String::from(descriptor), &String::from(name), vendor, product, vibrator != 0);
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_input_Gamepads_disconnected(_env: JNIEnv, _class: JClass, device: i32) {
    AndroidInputBackend::shared().disconnected(device);
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_input_Gamepads_key(_env: JNIEnv, _class: JClass, device: i32, keycode: i32, down: jboolean) -> jboolean {
    AndroidInputBackend::shared().key(device, keycode, down != 0).into()
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_input_Gamepads_axes(env: JNIEnv, _class: JClass, device: i32, values: JFloatArray) -> jboolean {
    let mut axes = [0.0; AndroidInputBackend::AXES];
    if env.get_float_array_region(&values, 0, &mut axes).is_err() {
        return 0;
    }
    AndroidInputBackend::shared().axes(device, &axes).into()
}
