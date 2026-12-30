//! Gamepads Android reports through `InputDevice` and the input events of
//! Polymer's focused window, published to the input hub.
#![cfg(target_os = "android")]

mod java;

use dashmap::DashMap;
use parking_lot::Mutex;
use polymer_input::{
    BackendError, BackendHandle, BackendId, Capabilities, DeviceDescriptor, DeviceId, DeviceRole,
    DeviceState, Feedback, GamepadButton, InputBackend,
};
use std::sync::{Arc, OnceLock};

pub struct AndroidInputBackend {
    handle: Mutex<Option<BackendHandle>>,
    devices: DashMap<i32, Device>,
}

struct Device {
    id: DeviceId,
    face: [GamepadButton; 4],
    state: DeviceState,
    hat: [i8; 2],
}

static BACKEND: OnceLock<Arc<AndroidInputBackend>> = OnceLock::new();

impl AndroidInputBackend {
    pub const ID: BackendId = BackendId::new("android");
    const AXES: usize = 10;

    /// The process's backend, which the Java side reports to.
    pub fn shared() -> Arc<Self> {
        BACKEND
            .get_or_init(|| {
                Arc::new(Self {
                    handle: Mutex::new(None),
                    devices: DashMap::new(),
                })
            })
            .clone()
    }

    fn button(keycode: u32, face: [GamepadButton; 4]) -> Option<GamepadButton> {
        Some(match keycode {
            ndk_sys::AKEYCODE_BUTTON_A => face[0],
            ndk_sys::AKEYCODE_BUTTON_B => face[1],
            ndk_sys::AKEYCODE_BUTTON_X => face[2],
            ndk_sys::AKEYCODE_BUTTON_Y => face[3],
            ndk_sys::AKEYCODE_BUTTON_L1 => GamepadButton::L,
            ndk_sys::AKEYCODE_BUTTON_R1 => GamepadButton::R,
            ndk_sys::AKEYCODE_BUTTON_THUMBL => GamepadButton::LeftStick,
            ndk_sys::AKEYCODE_BUTTON_THUMBR => GamepadButton::RightStick,
            ndk_sys::AKEYCODE_BUTTON_START => GamepadButton::Start,
            ndk_sys::AKEYCODE_BUTTON_SELECT => GamepadButton::Select,
            ndk_sys::AKEYCODE_BUTTON_MODE | ndk_sys::AKEYCODE_BACK => GamepadButton::Guide,
            ndk_sys::AKEYCODE_DPAD_UP => GamepadButton::DpadUp,
            ndk_sys::AKEYCODE_DPAD_DOWN => GamepadButton::DpadDown,
            ndk_sys::AKEYCODE_DPAD_LEFT => GamepadButton::DpadLeft,
            ndk_sys::AKEYCODE_DPAD_RIGHT => GamepadButton::DpadRight,
            _ => return None,
        })
    }

    fn face_buttons(descriptor: &str, name: &str) -> [GamepadButton; 4] {
        use GamepadButton::{A, B, X, Y};
        const LAYOUTS: &[([u8; 16], bool, bool)] =
            include!(concat!(env!("OUT_DIR"), "/layouts.rs"));
        let mut face = [A, B, X, Y];
        for identity in [descriptor, name] {
            let mut guid = [0; 16];
            let len = identity.len().min(guid.len());
            guid[..len].copy_from_slice(&identity.as_bytes()[..len]);
            if let Some(&(_, ab, xy)) = LAYOUTS.iter().find(|(id, ..)| *id == guid) {
                if ab {
                    face.swap(0, 1);
                }
                if xy {
                    face.swap(2, 3);
                }
                break;
            }
        }
        face
    }

    pub(crate) fn connected(
        &self,
        device: i32,
        descriptor: &str,
        name: &str,
        vendor: i32,
        product: i32,
        vibrator: bool,
        motion: bool,
    ) {
        let id = DeviceId::new(Self::ID, descriptor);
        let mut capabilities = Capabilities::default();
        if vibrator {
            capabilities |= Capabilities::RUMBLE;
        }
        if motion {
            capabilities |= Capabilities::ACCELEROMETER | Capabilities::GYROSCOPE;
        }
        let description = DeviceDescriptor {
            id: id.clone(),
            name: Arc::from(name),
            profile: None,
            vendor_id: u16::try_from(vendor).ok().filter(|vendor| *vendor != 0),
            product_id: u16::try_from(product).ok().filter(|product| *product != 0),
            serial: None,
            role: DeviceRole::Whole,
            capabilities,
        };
        self.devices.insert(
            device,
            Device {
                id,
                face: Self::face_buttons(descriptor, name),
                state: DeviceState::default(),
                hat: [0; 2],
            },
        );
        if let Some(handle) = &*self.handle.lock() {
            handle.connected(description);
        }
    }

    pub(crate) fn disconnected(&self, device: i32) {
        if let Some((_, device)) = self.devices.remove(&device)
            && let Some(handle) = &*self.handle.lock()
        {
            handle.disconnected(&device.id);
        }
    }

    /// Returns whether the key belongs to a gamepad Polymer reads.
    pub(crate) fn key(&self, device: i32, keycode: i32, down: bool) -> bool {
        let (Some(mut entry), Ok(keycode)) =
            (self.devices.get_mut(&device), u32::try_from(keycode))
        else {
            return false;
        };
        let face = entry.face;
        let gamepad = &mut entry.state.gamepad;
        match keycode {
            ndk_sys::AKEYCODE_BUTTON_L2 => gamepad.left_trigger = if down { u16::MAX } else { 0 },
            ndk_sys::AKEYCODE_BUTTON_R2 => gamepad.right_trigger = if down { u16::MAX } else { 0 },
            _ => {
                let Some(button) = Self::button(keycode, face) else {
                    return false;
                };
                if down {
                    gamepad.buttons |= button.mask();
                } else {
                    gamepad.buttons &= !button.mask();
                }
            }
        }
        self.publish(&entry);
        true
    }

    /// `values` are AXIS_X, AXIS_Y, AXIS_Z, AXIS_RZ, AXIS_LTRIGGER,
    /// AXIS_RTRIGGER, AXIS_BRAKE, AXIS_GAS, AXIS_HAT_X and AXIS_HAT_Y.
    pub(crate) fn axes(&self, device: i32, values: &[f32; Self::AXES]) -> bool {
        let Some(mut entry) = self.devices.get_mut(&device) else {
            return false;
        };
        let stick = |value: f32| (value.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
        let trigger = |value: f32, alternate: f32| {
            (value.max(alternate).clamp(0.0, 1.0) * f32::from(u16::MAX)) as u16
        };
        let hat = [values[8].round() as i8, values[9].round() as i8];
        let previous = std::mem::replace(&mut entry.hat, hat);
        let gamepad = &mut entry.state.gamepad;
        gamepad.left_stick = [stick(values[0]), stick(values[1])];
        gamepad.right_stick = [stick(values[2]), stick(values[3])];
        gamepad.left_trigger = trigger(values[4], values[6]);
        gamepad.right_trigger = trigger(values[5], values[7]);
        if hat != previous {
            for (button, pressed) in [
                (GamepadButton::DpadLeft, hat[0] < 0),
                (GamepadButton::DpadRight, hat[0] > 0),
                (GamepadButton::DpadUp, hat[1] < 0),
                (GamepadButton::DpadDown, hat[1] > 0),
            ] {
                if pressed {
                    gamepad.buttons |= button.mask();
                } else {
                    gamepad.buttons &= !button.mask();
                }
            }
        }
        self.publish(&entry);
        true
    }

    /// Takes a reading of an accelerometer or gyroscope. A gamepad's own sensors read in Polymer's
    /// frame already. The device's own read in its natural frame, while the display is at `rotation`
    /// quarter turns: Polymer's frame is a gamepad's, and the screen is its face, so x runs right,
    /// y out of the screen and z down the screen toward the player.
    pub(crate) fn sensor(
        &self,
        device: i32,
        gyroscope: bool,
        rotation: Option<i32>,
        [x, y, z]: [f32; 3],
        timestamp: i64,
    ) {
        let Some(mut entry) = self.devices.get_mut(&device) else {
            return;
        };
        let [right, up] = match rotation {
            None => [x, -z],
            Some(1) => [-y, x],
            Some(2) => [-x, -y],
            Some(3) => [y, -x],
            Some(_) => [x, y],
        };
        let out = rotation.map_or(y, |_| z);
        let sensor = &mut entry.state.sensor;
        if gyroscope {
            sensor.gyroscope = [right, out, -up];
        } else {
            sensor.accelerometer = [right, out, -up];
        }
        sensor.sampled_at_ns = u64::try_from(timestamp).unwrap_or_default();
        self.publish(&entry);
    }

    fn publish(&self, device: &Device) {
        if let Some(handle) = &*self.handle.lock() {
            handle.publish(&device.id, &device.state);
        }
    }
}

impl InputBackend for AndroidInputBackend {
    fn id(&self) -> BackendId {
        Self::ID
    }

    fn start(&self, handle: BackendHandle) -> Result<(), BackendError> {
        *self.handle.lock() = Some(handle);
        java::Gamepads::start().map_err(|error| BackendError::Unavailable(error.to_string()))
    }

    fn shutdown(&self) {
        self.handle.lock().take();
        if let Err(error) = java::Gamepads::stop() {
            tracing::warn!("android gamepads did not stop: {error}");
        }
    }

    fn apply_feedback(&self, device: &DeviceId, feedback: &Feedback) -> Result<(), BackendError> {
        let Feedback::Rumble {
            low_frequency,
            high_frequency,
            duration_ms,
        } = *feedback
        else {
            return Err(BackendError::Unsupported);
        };
        let Some(android) = self
            .devices
            .iter()
            .find(|entry| entry.id == *device)
            .map(|entry| *entry.key())
        else {
            return Err(BackendError::Unavailable(format!(
                "{device} is not connected"
            )));
        };
        java::Gamepads::vibrate(android, low_frequency, high_frequency, duration_ms)
            .map_err(|error| BackendError::Failed(error.to_string()))
    }
}
