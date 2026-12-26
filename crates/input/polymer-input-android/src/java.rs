use crate::AndroidInputBackend;
use jni::{
    JNIEnv,
    objects::{JClass, JFloatArray, JString, JValue},
    sys::jboolean,
};
use polymer_jni::JavaClass;
use std::io;

static GAMEPADS: JavaClass = JavaClass::new("gg.polymer.frontend.input.Gamepads");

/// `gg.polymer.frontend.input.Gamepads`, which watches `InputDevice`s and hands
/// Polymer's windows' gamepad events to the backend.
pub(crate) struct Gamepads;

impl Gamepads {
    pub(crate) fn start() -> io::Result<()> {
        GAMEPADS.with(|env, context, class| {
            env.call_static_method(
                class,
                "start",
                "(Landroid/content/Context;)V",
                &[JValue::Object(context)],
            )
            .map(drop)
        })
    }

    pub(crate) fn stop() -> io::Result<()> {
        GAMEPADS.with(|env, context, class| {
            env.call_static_method(
                class,
                "stop",
                "(Landroid/content/Context;)V",
                &[JValue::Object(context)],
            )
            .map(drop)
        })
    }

    pub(crate) fn vibrate(device: i32, low: u16, high: u16, duration_ms: u32) -> io::Result<()> {
        GAMEPADS.with(|env, _, class| {
            let arguments = [
                JValue::Int(device),
                JValue::Int(i32::from(low)),
                JValue::Int(i32::from(high)),
                JValue::Int(duration_ms.min(i32::MAX as u32) as i32),
            ];
            env.call_static_method(class, "vibrate", "(IIII)V", &arguments)
                .map(drop)
        })
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_input_Gamepads_connected(
    mut env: JNIEnv,
    _class: JClass,
    device: i32,
    descriptor: JString,
    name: JString,
    vendor: i32,
    product: i32,
    vibrator: jboolean,
    motion: jboolean,
) {
    let (Ok(descriptor), Ok(name)) = (env.get_string(&descriptor), env.get_string(&name)) else {
        return;
    };
    AndroidInputBackend::shared().connected(
        device,
        &String::from(descriptor),
        &String::from(name),
        vendor,
        product,
        vibrator != 0,
        motion != 0,
    );
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_input_Gamepads_disconnected(
    _env: JNIEnv,
    _class: JClass,
    device: i32,
) {
    AndroidInputBackend::shared().disconnected(device);
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_input_Gamepads_key(
    _env: JNIEnv,
    _class: JClass,
    device: i32,
    keycode: i32,
    down: jboolean,
) -> jboolean {
    AndroidInputBackend::shared()
        .key(device, keycode, down != 0)
        .into()
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_input_Gamepads_axes(
    env: JNIEnv,
    _class: JClass,
    device: i32,
    values: JFloatArray,
) -> jboolean {
    let mut axes = [0.0; AndroidInputBackend::AXES];
    if env.get_float_array_region(&values, 0, &mut axes).is_err() {
        return 0;
    }
    AndroidInputBackend::shared().axes(device, &axes).into()
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_input_Gamepads_sensor(
    env: JNIEnv,
    _class: JClass,
    device: i32,
    gyroscope: jboolean,
    attached: jboolean,
    rotation: i32,
    values: JFloatArray,
    timestamp: i64,
) {
    let mut reading = [0.0; 3];
    if env.get_float_array_region(&values, 0, &mut reading).is_ok() {
        AndroidInputBackend::shared().sensor(
            device,
            gyroscope != 0,
            (attached != 0).then_some(rotation),
            reading,
            timestamp,
        );
    }
}
