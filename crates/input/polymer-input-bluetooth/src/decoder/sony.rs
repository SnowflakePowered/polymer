use super::{BluetoothControllerDevice, DecodedInput, GamepadState, PointerSource};
use polymer_bluetooth::devices::{
    SensorCalibration,
    sony::{SonyEnhancedDevice, dualsense, dualshock4, motion::FactoryCalibration},
};
use polymer_input::{Calibration, Capabilities, DeviceRole, GamepadButton};
use std::time::Instant;

pub struct SonyTouchDecoder {
    model: SonyEnhancedDevice,
    calibration: Calibration,
    sensors: SonySensors,
}

impl SonyTouchDecoder {
    const DUALSHOCK4_SENSORS: SonySensorFormat = SonySensorFormat {
        timestamp_mask: u16::MAX as u32,
        tick_ns: [16_000, 3],
        touch_extent: [1920.0, 942.0],
    };
    const DUALSENSE_SENSORS: SonySensorFormat = SonySensorFormat {
        timestamp_mask: u32::MAX,
        tick_ns: [1000, 3],
        touch_extent: [1920.0, 1080.0],
    };

    pub fn new(model: SonyEnhancedDevice) -> Self {
        Self {
            model,
            calibration: Calibration::default(),
            sensors: SonySensors::default(),
        }
    }

    fn decode_dualshock4(&mut self, data: &[u8]) -> Option<(GamepadState, Option<u8>, bool)> {
        let report = dualshock4::protocol::InputReport::parse(data)?;
        let mut state = SonyControls::state(
            report.sticks,
            report.triggers,
            u32::from_le_bytes([
                report.buttons[0],
                report.buttons[1],
                report.buttons[2] & 3,
                0,
            ]),
        );
        self.sensors.read(
            &Self::DUALSHOCK4_SENSORS,
            [report.accelerometer, report.gyroscope].map(|axes| axes.map(|v| v.get())),
            u32::from(report.timestamp.get()),
            report.latest_touch(),
            &mut state,
        );
        let cable = report.status[0] & 0x10 != 0;
        let level = report.status[0] & 15;
        let battery_level = match level {
            0..=10 => Some((level * 10 + 5).min(100)),
            11 if cable => Some(100),
            _ => None,
        };
        Some((state, battery_level, cable && level <= 10))
    }

    fn decode_dualsense(&mut self, data: &[u8]) -> Option<(GamepadState, Option<u8>, bool)> {
        let report = dualsense::protocol::InputReport::parse(data)?;
        let mut state = SonyControls::state(report.sticks, report.triggers, report.buttons.get());
        self.sensors.read(
            &Self::DUALSENSE_SENSORS,
            [report.accelerometer, report.gyroscope].map(|axes| axes.map(|v| v.get())),
            report.timestamp.get(),
            Some(&report.touch),
            &mut state,
        );
        let charge = report.status[0] >> 4;
        let battery_level = match charge {
            0 | 1 => Some(((report.status[0] & 15) * 10 + 5).min(100)),
            2 => Some(100),
            _ => None,
        };
        Some((state, battery_level, charge == 1))
    }
}

impl BluetoothControllerDevice for SonyTouchDecoder {
    fn set_sensor_calibration(&mut self, calibration: Option<SensorCalibration>) {
        self.sensors.calibration = calibration;
    }
    fn additional_capabilities(&self) -> Capabilities {
        Capabilities::ACCELEROMETER
            | Capabilities::GYROSCOPE
            | Capabilities::TOUCHPAD
            | Capabilities::POINTER_SURFACE
            | Capabilities::POINTER_CONTACT
            | Capabilities::CALIBRATE_MOTION_BIAS
            | Capabilities::CALIBRATE_MOTION_SCALE
    }
    fn decode(&mut self, data: &[u8], _: Instant) -> Option<DecodedInput> {
        let (state, battery_level, charging) = match self.model {
            SonyEnhancedDevice::DualShock4 => self.decode_dualshock4(data)?,
            SonyEnhancedDevice::DualSense => self.decode_dualsense(data)?,
        };
        Some(DecodedInput {
            state,
            role: DeviceRole::Whole,
            battery_level,
            charging,
            pointer_source: Some(PointerSource::Touchpad),
            motion: None,
        })
    }
    fn calibration(&self) -> &Calibration {
        &self.calibration
    }
    fn calibration_mut(&mut self) -> &mut Calibration {
        &mut self.calibration
    }
}

pub(super) struct SonyControls;

impl SonyControls {
    pub fn state(sticks: [u8; 4], triggers: [u8; 2], bits: u32) -> GamepadState {
        use GamepadButton::*;
        let sticks =
            sticks.map(|v| ((i32::from(v) - 128) * 32767 / 127).clamp(-32768, 32767) as i16);
        let mut state = GamepadState {
            left_stick: [sticks[0], sticks[1]],
            right_stick: [sticks[2], sticks[3]],
            left_trigger: u16::from(triggers[0]) * 257,
            right_trigger: u16::from(triggers[1]) * 257,
            ..Default::default()
        };
        for (bit, button) in [
            (4, X),
            (5, A),
            (6, B),
            (7, Y),
            (8, L),
            (9, R),
            (12, Select),
            (13, Start),
            (14, LeftStick),
            (15, RightStick),
            (16, Guide),
            (17, Touchpad),
            (18, Misc1),
        ] {
            if bits & (1 << bit) != 0 {
                state.buttons |= button.mask();
            }
        }
        let hats = [
            DpadUp.mask(),
            DpadUp.mask() | DpadRight.mask(),
            DpadRight.mask(),
            DpadRight.mask() | DpadDown.mask(),
            DpadDown.mask(),
            DpadDown.mask() | DpadLeft.mask(),
            DpadLeft.mask(),
            DpadLeft.mask() | DpadUp.mask(),
        ];
        state.buttons |= hats.get((bits & 15) as usize).copied().unwrap_or(0);
        state
    }
}

pub(super) struct SonySensorFormat {
    pub timestamp_mask: u32,
    pub tick_ns: [u64; 2],
    pub touch_extent: [f32; 2],
}

#[derive(Default)]
pub(super) struct SonySensors {
    pub calibration: Option<SensorCalibration>,
    last_timestamp: Option<u32>,
    elapsed_ticks: u64,
    touch: SonyTouchState,
}

impl SonySensors {
    pub fn read(
        &mut self,
        format: &SonySensorFormat,
        motion: [[i16; 3]; 2],
        timestamp: u32,
        touch: Option<&[polymer_bluetooth::devices::sony::protocol::TouchContact; 2]>,
        state: &mut GamepadState,
    ) {
        let calibration = self.calibration.unwrap_or_else(FactoryCalibration::nominal);
        state.accelerometer = calibration.acceleration(motion[0]);
        state.gyroscope = calibration.rotation(motion[1]);
        if let Some(previous) = self.last_timestamp {
            self.elapsed_ticks +=
                u64::from(timestamp.wrapping_sub(previous) & format.timestamp_mask);
        }
        self.last_timestamp = Some(timestamp);
        state.sensor_timestamp_ns =
            Some(self.elapsed_ticks * format.tick_ns[0] / format.tick_ns[1]);
        self.touch.apply(touch, format.touch_extent, state);
    }
}

#[derive(Default)]
struct SonyTouchState {
    primary: Option<u8>,
    last_pointer: [i16; 2],
    contacts: [super::TouchContact; 2],
}

impl SonyTouchState {
    pub fn apply(
        &mut self,
        touch: Option<&[polymer_bluetooth::devices::sony::protocol::TouchContact; 2]>,
        extent: [f32; 2],
        state: &mut GamepadState,
    ) {
        if let Some(touch) = touch {
            self.update(touch, extent, state);
        } else {
            state.pointer = self.last_pointer;
            state.touch_contacts = Some(self.contacts);
        }
    }

    fn update(
        &mut self,
        touch: &[polymer_bluetooth::devices::sony::protocol::TouchContact; 2],
        extent: [f32; 2],
        state: &mut GamepadState,
    ) {
        let contacts = std::array::from_fn(|i| {
            let contact = &touch[i];
            super::TouchContact {
                id: contact.id(),
                active: contact.active(),
                position: if contact.active() {
                    contact.position()
                } else {
                    [0; 2]
                },
            }
        });
        // Retain the same finger while both are down, regardless of slot order.
        let primary = contacts
            .iter()
            .find(|c| c.active && Some(c.id) == self.primary)
            .or_else(|| contacts.iter().find(|c| c.active));
        self.primary = primary.map(|c| c.id);
        if let Some(contact) = primary {
            self.last_pointer = std::array::from_fn(|axis| {
                let extent = extent[axis];
                super::pointer_axis(f32::from(contact.position[axis]) / extent)
            });
        }
        state.pointer = self.last_pointer;
        self.contacts = contacts;
        state.touch_contacts = Some(contacts);
    }
}
