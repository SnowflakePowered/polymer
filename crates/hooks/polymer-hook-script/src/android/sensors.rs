use super::{Input, JAVA};
use crate::{
    native::Native,
    platform::{Detour, Platform},
};
use jni::objects::JValue;
use ndk_sys::{
    ASENSOR_TYPE_ACCELEROMETER, ASENSOR_TYPE_GAME_ROTATION_VECTOR, ASENSOR_TYPE_GRAVITY,
    ASENSOR_TYPE_GYROSCOPE, ASENSOR_TYPE_ROTATION_VECTOR, ASensorEvent,
};
use polymer_hook_input::HookInput;
use rquickjs::function::Opt;
use std::{
    ffi::c_void,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering},
    },
};

static SENSORS: OnceLock<Sensors> = OnceLock::new();

/// Rewrites every accelerometer and gyroscope reading the guest takes from a sensor queue, Java's and
/// the NDK's alike, with one player's motion as its port maps it. The screen stops rotating once the guest
/// reads the device's motion.
pub(super) struct Sensors {
    hub: Arc<HookInput>,
    player: u8,
    upright: bool,
    detour: Detour,
    rotation: AtomicI32,
    checked: AtomicI64,
    locked: AtomicBool,
}

type Read = unsafe extern "C" fn(*mut c_void, *mut ASensorEvent, usize) -> isize;

impl Sensors {
    const READ: &'static std::ffi::CStr = c"_ZN7android16SensorEventQueue4readEP12ASensorEventm";
    const ROTATION_INTERVAL_NS: i64 = 1_000_000_000;

    /// Hands the guest `player`'s motion, in the frame of a display that is never rotated when `upright`.
    /// Returns whether the sensor queues are hooked.
    pub(super) fn install(player: u8, Opt(upright): Opt<bool>) -> bool {
        let Some(hub) = Input::hub() else {
            return false;
        };
        let target = Platform::symbol(Platform::module(Some("libsensor.so")), Self::READ);
        if target == 0 || SENSORS.get().is_some() {
            return false;
        }
        // SAFETY: the detour only ever calls `read` with the arguments of `SensorEventQueue::read`.
        let replacement = unsafe { std::mem::transmute::<Read, Native>(Self::read) };
        let sensors = SENSORS.get_or_init(|| Self {
            hub,
            player,
            upright: upright.unwrap_or_default(),
            detour: Detour::new(target, replacement),
            rotation: AtomicI32::new(0),
            checked: AtomicI64::new(i64::MIN),
            locked: AtomicBool::new(false),
        });
        sensors.detour.enable()
    }

    unsafe extern "C" fn read(
        queue: *mut c_void,
        events: *mut ASensorEvent,
        count: usize,
    ) -> isize {
        let Some(sensors) = SENSORS.get() else {
            return -1;
        };
        // SAFETY: the trampoline runs the original `SensorEventQueue::read`.
        let original = unsafe { std::mem::transmute::<usize, Read>(sensors.detour.trampoline()) };
        let read = unsafe { original(queue, events, count) };
        if let Ok(length) = usize::try_from(read)
            && length > 0
        {
            // SAFETY: the original wrote `length` events into `events`.
            let events = unsafe { std::slice::from_raw_parts_mut(events, length) };
            sensors.lock_rotation(events);
            sensors.rewrite(events);
        }
        read
    }

    fn lock_rotation(&self, events: &[ASensorEvent]) {
        let motion = events.iter().any(|event| {
            matches!(
                event.type_,
                ASENSOR_TYPE_ACCELEROMETER
                    | ASENSOR_TYPE_GYROSCOPE
                    | ASENSOR_TYPE_GRAVITY
                    | ASENSOR_TYPE_ROTATION_VECTOR
                    | ASENSOR_TYPE_GAME_ROTATION_VECTOR
            )
        });
        if !motion || self.locked.swap(true, Ordering::Relaxed) {
            return;
        }
        let Some(mut env) = JAVA
            .get()
            .and_then(|java| java.vm.attach_current_thread_permanently().ok())
        else {
            return;
        };
        let locked = env.with_local_frame(4, |env| -> jni::errors::Result<()> {
            let thread = env
                .call_static_method(
                    "android/app/ActivityThread",
                    "currentActivityThread",
                    "()Landroid/app/ActivityThread;",
                    &[],
                )?
                .l()?;
            let instrumentation = env
                .get_field(&thread, "mInstrumentation", "Landroid/app/Instrumentation;")?
                .l()?;
            env.call_method(&instrumentation, "lockRotation", "()V", &[])?
                .v()
        });
        if let Err(error) = locked {
            let _ = env.exception_clear();
            tracing::warn!("the screen still rotates with the device: {error}");
        }
    }

    fn rewrite(&self, events: &mut [ASensorEvent]) {
        let Some(state) = self
            .hub
            .resolved(self.player)
            .filter(|state| state.sensor.sampled_at_ns != 0)
        else {
            return;
        };
        for event in events {
            let values = match event.type_ {
                ASENSOR_TYPE_ACCELEROMETER => state.sensor.accelerometer,
                ASENSOR_TYPE_GYROSCOPE => state.sensor.gyroscope,
                _ => continue,
            };
            let rotation = if self.upright {
                0
            } else {
                self.rotation(event.timestamp)
            };
            let natural = Self::natural(values, rotation);
            // SAFETY: accelerometer and gyroscope events carry their vector in the first three floats.
            unsafe { event.__bindgen_anon_1.__bindgen_anon_1.data[..3].copy_from_slice(&natural) };
        }
    }

    /// Polymer's gamepad frame, x right, y out of the face and z toward the player, in the device's
    /// natural frame while its display is at `rotation` quarter turns: the input backend's frame turned back.
    fn natural([right, out, toward]: [f32; 3], rotation: i32) -> [f32; 3] {
        let up = -toward;
        let [x, y] = match rotation {
            1 => [up, -right],
            2 => [-right, -up],
            3 => [-up, right],
            _ => [right, up],
        };
        [x, y, out]
    }

    /// The display's rotation, looked up again once a second of sensor time has passed.
    fn rotation(&self, now: i64) -> i32 {
        let checked = self.checked.load(Ordering::Relaxed);
        if now.saturating_sub(checked) >= Self::ROTATION_INTERVAL_NS {
            self.checked.store(now, Ordering::Relaxed);
            if let Some(rotation) = Self::display_rotation() {
                self.rotation.store(rotation, Ordering::Relaxed);
            }
        }
        self.rotation.load(Ordering::Relaxed)
    }

    fn display_rotation() -> Option<i32> {
        let java = JAVA.get()?;
        let mut env = java.vm.attach_current_thread_permanently().ok()?;
        let rotation = env.with_local_frame(8, |env| -> jni::errors::Result<i32> {
            let application = env
                .call_static_method(
                    "android/app/ActivityThread",
                    "currentApplication",
                    "()Landroid/app/Application;",
                    &[],
                )?
                .l()?;
            let name = env.new_string("display")?;
            let manager = env
                .call_method(
                    &application,
                    "getSystemService",
                    "(Ljava/lang/String;)Ljava/lang/Object;",
                    &[JValue::Object(&name)],
                )?
                .l()?;
            let display = env
                .call_method(
                    &manager,
                    "getDisplay",
                    "(I)Landroid/view/Display;",
                    &[JValue::Int(0)],
                )?
                .l()?;
            env.call_method(&display, "getRotation", "()I", &[])?.i()
        });
        if rotation.is_err() {
            let _ = env.exception_clear();
        }
        rotation.ok()
    }
}
