use polymer_bluetooth::manager::{SetPlayerIndex, SetRumble};
use polymer_bluetooth::{BluetoothManager, ConnectedController, SessionId, devices::ProfileId};
use polymer_input::{
    BackendError, Calibration, Capabilities, DeviceDescriptor, DeviceId, DeviceRole, DeviceState,
    Feedback, GamepadButton, RawHidFilter,
};
use std::{sync::Arc, time::Instant};

pub mod dualshock3;
mod sony;
pub mod switch;
pub mod switch2;
pub mod wiimote;

use polymer_bluetooth::devices::sony::SonyEnhancedDevice;
use sony::SonyTouchDecoder;
use switch::SwitchDecoder;
use switch2::{Switch2Decoder, Switch2Kind};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GamepadState {
    pub touch_contacts: Option<[TouchContact; 2]>,
    pub sensor_timestamp_ns: Option<u64>,
    pub buttons: u32,
    pub pressure: polymer_input::ButtonPressure,
    pub left_stick: [i16; 2],
    pub right_stick: [i16; 2],
    pub left_trigger: u16,
    pub right_trigger: u16,
    pub pointer: [i16; 2],
    pub accelerometer: [f32; 3],
    pub gyroscope: [f32; 3],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TouchContact {
    pub id: u8,
    pub active: bool,
    /// Raw device coordinates; released contacts have no valid position.
    pub position: [u16; 2],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PointerSource {
    IrCamera,
    Optical,
    AirMouse,
    Touchpad,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimedMotionVector {
    pub value: [f32; 3],
    pub sampled_at: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionFrame {
    /// Unit quaternion in `w, x, y, z` order.
    pub orientation: [f32; 4],
    pub orientation_sampled_at: Instant,
    /// Raw accelerometer history. Precision keyframes retain the most recent
    /// history because they carry a filtered vector instead of new ADC samples.
    pub accelerometer: [TimedMotionVector; 3],
    /// Raw gyroscope history, retained across precision keyframes.
    pub gyroscope: [TimedMotionVector; 2],
    /// Filtered Q16.16 acceleration carried by a precision keyframe.
    pub filtered_accelerometer: Option<TimedMotionVector>,
    /// Whether `accelerometer` and `gyroscope` were updated by this packet.
    pub raw_samples_updated: bool,
    pub temperature_celsius: f32,
    pub sensor_timestamp: u16,
    pub elapsed_ticks: u16,
}

#[derive(Clone, Copy, Debug)]
pub struct DecodedInput {
    pub state: GamepadState,
    pub role: DeviceRole,
    pub battery_level: Option<u8>,
    pub charging: bool,
    pub pointer_source: Option<PointerSource>,
    pub motion: Option<MotionFrame>,
}

pub trait BluetoothControllerDevice: Send + Sync {
    fn set_sensor_calibration(
        &mut self,
        _calibration: Option<polymer_bluetooth::devices::SensorCalibration>,
    ) {
    }
    fn set_ds3_motion(
        &mut self,
        _motion: Option<polymer_bluetooth::devices::sony::dualshock3::motion::MotionState>,
    ) {
    }
    fn decode(&mut self, report: &[u8], received_at: Instant) -> Option<DecodedInput>;
    fn calibration(&self) -> &Calibration;
    fn calibration_mut(&mut self) -> &mut Calibration;

    fn descriptor(&self, id: DeviceId, connected: &ConnectedController) -> DeviceDescriptor {
        DeviceDescriptor {
            id,
            name: Arc::from(
                connected
                    .identity
                    .name
                    .as_deref()
                    .unwrap_or(connected.profile_id.as_str()),
            ),
            profile: Some(Arc::from(connected.profile_id.as_str())),
            vendor_id: connected.vendor_product.map(|ids| ids.vendor_id),
            product_id: connected.vendor_product.map(|ids| ids.product_id),
            serial: DeviceDescriptor::serial_uuid(&connected.controller_id.address.to_string()),
            role: self.role(),
            capabilities: self.capabilities(),
        }
    }

    fn role(&self) -> DeviceRole {
        DeviceRole::Whole
    }

    fn additional_capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::RUMBLE
            | Capabilities::PLAYER_LED
            | Capabilities::BATTERY
            | Capabilities::RAW_HID
            | Capabilities::CALIBRATE_STICK_CENTER
            | Capabilities::CALIBRATE_STICK_RANGE
            | Capabilities::CALIBRATE_DEAD_ZONE
            | self.additional_capabilities()
    }

    fn apply_feedback(
        &mut self,
        manager: &BluetoothManager,
        session: SessionId,
        feedback: &Feedback,
    ) -> Result<(), BackendError> {
        match feedback {
            Feedback::Rumble {
                low_frequency,
                high_frequency,
                ..
            } => {
                manager.actor.do_send(SetRumble {
                    session_id: session,
                    low_frequency: *low_frequency,
                    high_frequency: *high_frequency,
                });
            }
            Feedback::PlayerLed { index } => {
                manager.actor.do_send(SetPlayerIndex {
                    session_id: session,
                    index: *index,
                });
            }
            Feedback::Calibrate(calibration) => {
                *self.calibration_mut() = calibration.clone();
            }
            Feedback::Recenter | Feedback::HdRumble(_) | Feedback::HomeLed { .. } => {
                return Err(BackendError::Unsupported);
            }
        }
        Ok(())
    }

    fn apply_calibration(&self, state: &mut DeviceState) {
        self.calibration().correct(state);
        self.calibration().shape(state);
    }

    fn raw_hid_filter(&self) -> Option<Arc<dyn RawHidFilter>> {
        None
    }
}

pub fn for_profile(profile: &ProfileId) -> Option<Box<dyn BluetoothControllerDevice>> {
    match profile.as_str() {
        "sony.dualshock4" => Some(Box::new(SonyTouchDecoder::new(
            SonyEnhancedDevice::DualShock4,
        ))),
        "sony.dualshock3" => Some(Box::new(dualshock3::DualShock3Decoder::default())),
        "sony.dualsense" => Some(Box::new(SonyTouchDecoder::new(
            SonyEnhancedDevice::DualSense,
        ))),
        "nintendo.wiimote.original" | "nintendo.wiimote.plus" | "nintendo.wiimote.unknown" => {
            Some(Box::new(wiimote::WiimoteDecoder::default()))
        }
        "nintendo.switch.pro" => Some(Box::new(SwitchDecoder::new(DeviceRole::Whole, true, true))),
        "nintendo.switch.joycon-left" => Some(Box::new(SwitchDecoder::new(
            DeviceRole::LeftHalf,
            true,
            false,
        ))),
        "nintendo.switch.joycon-right" => Some(Box::new(SwitchDecoder::new(
            DeviceRole::RightHalf,
            false,
            true,
        ))),
        "nintendo.switch.nso-nes" | "nintendo.switch.nso-snes" | "nintendo.switch.nso-genesis" => {
            Some(Box::new(SwitchDecoder::new(
                DeviceRole::Whole,
                false,
                false,
            )))
        }
        "nintendo.switch.nso-n64" => {
            Some(Box::new(SwitchDecoder::new(DeviceRole::Whole, true, false)))
        }
        "nintendo.switch2.joycon-left" => {
            Some(Box::new(Switch2Decoder::new(Switch2Kind::JoyConLeft)))
        }
        "nintendo.switch2.joycon-right" => {
            Some(Box::new(Switch2Decoder::new(Switch2Kind::JoyConRight)))
        }
        "nintendo.switch2.pro" => Some(Box::new(Switch2Decoder::new(Switch2Kind::Pro))),
        "nintendo.switch2.nso-gamecube" => {
            Some(Box::new(Switch2Decoder::new(Switch2Kind::GameCube)))
        }
        _ => None,
    }
}

pub(crate) fn unsupported() -> Box<dyn BluetoothControllerDevice> {
    Box::new(UnsupportedControllerDevice {
        calibration: Calibration::default(),
    })
}

struct UnsupportedControllerDevice {
    calibration: Calibration,
}

impl BluetoothControllerDevice for UnsupportedControllerDevice {
    fn decode(&mut self, _report: &[u8], _received_at: Instant) -> Option<DecodedInput> {
        None
    }

    fn calibration(&self) -> &Calibration {
        &self.calibration
    }

    fn calibration_mut(&mut self) -> &mut Calibration {
        &mut self.calibration
    }
}

pub(crate) fn set_button(state: &mut GamepadState, pressed: bool, button: GamepadButton) {
    if pressed {
        state.buttons |= button.mask();
    }
}

pub(crate) fn decode_packed_stick_12bit(data: &[u8; 3]) -> [i16; 2] {
    let normalize = |raw: u16| {
        let centered = i32::from(raw) - 2048;
        (centered * 32767 / 2047).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
    };
    let x = u16::from(data[0]) | (u16::from(data[1] & 0x0f) << 8);
    let y = u16::from(data[1] >> 4) | (u16::from(data[2]) << 4);
    [normalize(x), normalize(y).saturating_neg()]
}

pub(crate) fn pointer_axis(value: f32) -> i16 {
    ((value.clamp(0.0, 1.0) * 65535.0).round() as i32 - 32768) as i16
}
