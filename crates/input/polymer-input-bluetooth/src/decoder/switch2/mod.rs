use super::{
    BluetoothControllerDevice, DecodedInput, GamepadState, PointerSource,
    decode_packed_stick_12bit, set_button,
};
use polymer_input::{Calibration, Capabilities, DeviceRole, GamepadButton};
use std::time::Instant;
use zerocopy::{FromBytes, Immutable, KnownLayout, Unaligned};

mod motion;

use motion::{NativeMotionDecoder, NativeMotionLayout};

#[derive(FromBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct ReportHeader {
    _report_id: u8,
    status: u8,
}

#[derive(FromBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct HalfReport {
    _report_id: u8,
    _status: u8,
    buttons: [u8; 2],
    _reserved_0: u8,
    stick: [u8; 3],
    _reserved_1: u8,
    optical_dx: [u8; 2],
    optical_dy: [u8; 2],
    _reserved_2: u8,
}

#[derive(FromBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct FullReport {
    _report_id: u8,
    _status: u8,
    buttons: [u8; 3],
    left_stick: [u8; 3],
    right_stick: [u8; 3],
    _reserved: u8,
    left_trigger: u8,
    right_trigger: u8,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Switch2Kind {
    JoyConLeft,
    JoyConRight,
    Pro,
    GameCube,
}

impl Switch2Kind {
    fn role(self) -> DeviceRole {
        match self {
            Self::JoyConLeft => DeviceRole::LeftHalf,
            Self::JoyConRight => DeviceRole::RightHalf,
            Self::Pro | Self::GameCube => DeviceRole::Whole,
        }
    }

    fn is_half(self) -> bool {
        matches!(self, Self::JoyConLeft | Self::JoyConRight)
    }

    fn decode_half(self, report: &[u8], state: &mut GamepadState) -> Option<PointerSource> {
        const LEFT: &[(u16, GamepadButton)] = &[
            (0x0080, GamepadButton::LeftStick),
            (0x0040, GamepadButton::Select),
            (0x0020, GamepadButton::LeftPaddle1),
            (0x0010, GamepadButton::L),
            (0x0008, GamepadButton::DpadUp),
            (0x0004, GamepadButton::DpadLeft),
            (0x0002, GamepadButton::DpadRight),
            (0x0001, GamepadButton::DpadDown),
            (0x8000, GamepadButton::LeftPaddle2),
            (0x4000, GamepadButton::RightPaddle2),
            (0x0100, GamepadButton::Misc1),
        ];
        const RIGHT: &[(u16, GamepadButton)] = &[
            (0x0080, GamepadButton::RightStick),
            (0x0040, GamepadButton::Start),
            (0x0020, GamepadButton::RightPaddle1),
            (0x0010, GamepadButton::R),
            (0x0008, GamepadButton::X),
            (0x0004, GamepadButton::Y),
            (0x0002, GamepadButton::A),
            (0x0001, GamepadButton::B),
            (0x8000, GamepadButton::RightPaddle2),
            (0x4000, GamepadButton::LeftPaddle2),
            (0x1000, GamepadButton::Misc1),
            (0x0100, GamepadButton::Guide),
        ];
        let (report, _) = HalfReport::ref_from_prefix(report).ok()?;
        let buttons = u16::from_le_bytes(report.buttons);
        let left = self == Self::JoyConLeft;
        for &(mask, button) in if left { LEFT } else { RIGHT } {
            set_button(state, buttons & mask != 0, button);
        }
        let stick = decode_packed_stick_12bit(&report.stick);
        if left {
            state.left_stick = stick;
        } else {
            state.right_stick = stick;
        }
        state.pointer = [
            i16::from_le_bytes(report.optical_dx),
            i16::from_le_bytes(report.optical_dy),
        ];
        Some(PointerSource::Optical)
    }

    fn decode_full(self, report: &[u8], state: &mut GamepadState) -> Option<()> {
        let (report, _) = FullReport::ref_from_prefix(report).ok()?;
        let buttons =
            u32::from_le_bytes([report.buttons[0], report.buttons[1], report.buttons[2], 0]);
        for (mask, button) in [
            (1 << 1, GamepadButton::A),
            (1, GamepadButton::B),
            (1 << 3, GamepadButton::X),
            (1 << 2, GamepadButton::Y),
            (1 << 6, GamepadButton::Start),
            (1 << 14, GamepadButton::Select),
            (1 << 16, GamepadButton::Guide),
            (1 << 7, GamepadButton::RightStick),
            (1 << 15, GamepadButton::LeftStick),
            (1 << 4, GamepadButton::R),
            (1 << 12, GamepadButton::L),
            (1 << 11, GamepadButton::DpadUp),
            (1 << 8, GamepadButton::DpadDown),
            (1 << 10, GamepadButton::DpadLeft),
            (1 << 9, GamepadButton::DpadRight),
            (1 << 17, GamepadButton::Misc1),
            (1 << 5, GamepadButton::RightPaddle1),
            (1 << 13, GamepadButton::LeftPaddle1),
        ] {
            set_button(state, buttons & mask != 0, button);
        }
        state.left_stick = decode_packed_stick_12bit(&report.left_stick);
        state.right_stick = decode_packed_stick_12bit(&report.right_stick);
        if self == Self::GameCube {
            state.left_trigger = u16::from(report.left_trigger) * 257;
            state.right_trigger = u16::from(report.right_trigger) * 257;
        }
        Some(())
    }
}

pub struct Switch2Decoder {
    kind: Switch2Kind,
    motion_decoder: NativeMotionDecoder,
    calibration: Calibration,
}

impl Switch2Decoder {
    pub fn new(kind: Switch2Kind) -> Self {
        Self {
            kind,
            motion_decoder: NativeMotionDecoder::default(),
            calibration: Calibration::default(),
        }
    }
}

impl BluetoothControllerDevice for Switch2Decoder {
    fn decode(&mut self, report: &[u8], received_at: Instant) -> Option<DecodedInput> {
        let (header, _) = ReportHeader::ref_from_prefix(report).ok()?;
        let mut state = GamepadState::default();
        let (pointer_source, layout) = if self.kind.is_half() {
            let source = self.kind.decode_half(report, &mut state)?;
            (Some(source), NativeMotionLayout::HALF_REPORT)
        } else {
            self.kind.decode_full(report, &mut state)?;
            (None, NativeMotionLayout::FULL_REPORT)
        };
        let mut input = DecodedInput {
            state,
            role: self.kind.role(),
            battery_level: Some((header.status >> 2) & 0x0f),
            charging: header.status & 0x02 != 0,
            pointer_source,
            motion: None,
        };
        self.motion_decoder
            .update_input(report, received_at, layout, &mut input);
        Some(input)
    }

    fn calibration(&self) -> &Calibration {
        &self.calibration
    }

    fn calibration_mut(&mut self) -> &mut Calibration {
        &mut self.calibration
    }

    fn role(&self) -> DeviceRole {
        self.kind.role()
    }

    fn additional_capabilities(&self) -> Capabilities {
        if self.kind.is_half() {
            Capabilities::POINTER_RELATIVE
        } else {
            Capabilities::default()
        }
    }
}
