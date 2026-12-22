//! Gamepads Android reports through `InputDevice` and the input events of
//! Polymer's focused window, published to the input hub.
#![cfg(target_os = "android")]

mod java;

use dashmap::DashMap;
use parking_lot::Mutex;
use polymer_input::{
    BackendError, BackendHandle, BackendId, Capabilities, DeviceDescriptor, DeviceId, DeviceRole, DeviceState, Feedback,
    GamepadButton, InputBackend,
};
use std::sync::{Arc, OnceLock};

pub struct AndroidInputBackend {
    handle: Mutex<Option<BackendHandle>>,
    devices: DashMap<i32, Device>,
}

struct Device {
    id: DeviceId,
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

    fn button(keycode: i32) -> Option<GamepadButton> {
        Some(match keycode {
            96 => GamepadButton::A,
            97 => GamepadButton::B,
            99 => GamepadButton::X,
            100 => GamepadButton::Y,
            102 => GamepadButton::L,
            103 => GamepadButton::R,
            106 => GamepadButton::LeftStick,
            107 => GamepadButton::RightStick,
            108 => GamepadButton::Start,
            109 => GamepadButton::Select,
            110 | 4 => GamepadButton::Guide,
            19 => GamepadButton::DpadUp,
            20 => GamepadButton::DpadDown,
            21 => GamepadButton::DpadLeft,
            22 => GamepadButton::DpadRight,
            _ => return None,
        })
    }

    pub(crate) fn connected(&self, device: i32, descriptor: &str, name: &str, vendor: i32, product: i32, vibrator: bool) {
        let id = DeviceId::new(Self::ID, descriptor);
        let capabilities = if vibrator { Capabilities::RUMBLE } else { Capabilities::default() };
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
        let Some(mut entry) = self.devices.get_mut(&device) else {
            return false;
        };
        let gamepad = &mut entry.state.gamepad;
        match keycode {
            104 => gamepad.left_trigger = if down { u16::MAX } else { 0 },
            105 => gamepad.right_trigger = if down { u16::MAX } else { 0 },
            _ => {
                let Some(button) = Self::button(keycode) else {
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
        let trigger = |value: f32, alternate: f32| (value.max(alternate).clamp(0.0, 1.0) * f32::from(u16::MAX)) as u16;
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
        let Some(android) = self.devices.iter().find(|entry| entry.id == *device).map(|entry| *entry.key()) else {
            return Err(BackendError::Unavailable(format!("{device} is not connected")));
        };
        java::Gamepads::vibrate(android, low_frequency, high_frequency, duration_ms)
            .map_err(|error| BackendError::Failed(error.to_string()))
    }
}
