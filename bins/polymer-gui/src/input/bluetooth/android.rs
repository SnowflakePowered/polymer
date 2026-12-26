use jni::{
    JNIEnv,
    objects::{JClass, JString, JValue},
    sys::jboolean,
};
use parking_lot::Mutex;
use polymer_jni::JavaClass;

static BLUETOOTH: JavaClass = JavaClass::new("gg.polymer.frontend.input.Bluetooth");
static RADIO: Mutex<Option<Radio>> = Mutex::new(None);

/// The device's Bluetooth radio, as `gg.polymer.frontend.input.Bluetooth` last reported it.
struct Radio {
    le: bool,
    edr: bool,
    name: String,
}

pub(super) struct BluetoothUi;

impl BluetoothUi {
    pub(super) fn start() -> Self {
        let started = BLUETOOTH.with(|env, context, class| {
            env.call_static_method(
                class,
                "start",
                "(Landroid/content/Context;)V",
                &[JValue::Object(context)],
            )
            .map(drop)
        });
        if let Err(error) = started {
            tracing::warn!("android bluetooth did not start: {error}");
        }
        Self
    }

    pub(super) fn set_session_active(&mut self, _active: bool) {}

    pub(super) fn connect(&mut self, _id: &str) -> Result<(), String> {
        Err("Bluetooth controllers are not available on Android".to_owned())
    }

    pub(super) fn forget(&mut self, _id: &str) -> Result<(), String> {
        Err("Bluetooth controllers are not available on Android".to_owned())
    }

    pub(super) fn disconnect(&mut self, _id: &str) {}

    pub(super) fn merge(&mut self, controllers: &mut serde_json::Value) {
        let radio = RADIO.lock();
        let Some(radio) = radio.as_ref() else {
            return;
        };
        let transports = [("ble", radio.le), ("edr", radio.edr)];
        for (key, on) in transports {
            controllers["availability"][key] = if on { "available" } else { "unavailable" }.into();
        }
        controllers["bluetoothAdapters"] = transports
            .into_iter()
            .filter(|(_, on)| *on)
            .map(|(key, _)| {
                serde_json::json!({ "transport": key, "name": radio.name, "scanning": false })
            })
            .collect();
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_input_Bluetooth_changed(
    mut env: JNIEnv,
    _class: JClass,
    le: jboolean,
    edr: jboolean,
    name: JString,
) {
    let name = env.get_string(&name).map(String::from).unwrap_or_default();
    *RADIO.lock() = Some(Radio {
        le: le != 0,
        edr: edr != 0,
        name,
    });
}
