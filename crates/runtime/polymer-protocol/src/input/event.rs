#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct KeyCode(&'static str);

impl KeyCode {
    pub fn new(value: &str) -> Self {
        Self(Self::known(value).unwrap_or("Unidentified"))
    }

    pub const fn as_str(self) -> &'static str {
        self.0
    }

    pub fn wire(self) -> u16 {
        Self::CODES
            .iter()
            .position(|code| *code == self.0)
            .unwrap_or(0) as u16
    }

    pub fn from_wire(value: u16) -> Self {
        Self(
            Self::CODES
                .get(usize::from(value))
                .copied()
                .unwrap_or("Unidentified"),
        )
    }

    fn known(value: &str) -> Option<&'static str> {
        Self::CODES.iter().copied().find(|code| *code == value)
    }

    const CODES: &'static [&'static str] = &[
        "Unidentified",
        "KeyA",
        "KeyC",
        "KeyD",
        "KeyE",
        "KeyF",
        "KeyH",
        "KeyI",
        "KeyJ",
        "KeyK",
        "KeyL",
        "KeyQ",
        "KeyS",
        "KeyV",
        "KeyW",
        "KeyX",
        "KeyZ",
        "Digit1",
        "Digit3",
        "Enter",
        "Backspace",
        "Home",
        "ArrowUp",
        "ArrowRight",
        "ArrowDown",
        "ArrowLeft",
        "ShiftLeft",
        "ControlLeft",
        "KeyB",
        "KeyG",
        "KeyM",
        "KeyN",
        "KeyO",
        "KeyP",
        "KeyR",
        "KeyT",
        "KeyU",
        "KeyY",
        "Digit0",
        "Digit2",
        "Digit4",
        "Digit5",
        "Digit6",
        "Digit7",
        "Digit8",
        "Digit9",
        "Escape",
        "Tab",
        "Space",
        "Backquote",
        "Minus",
        "Equal",
        "BracketLeft",
        "BracketRight",
        "Backslash",
        "Semicolon",
        "Quote",
        "Comma",
        "Period",
        "Slash",
        "IntlBackslash",
        "CapsLock",
        "ShiftRight",
        "ControlRight",
        "AltLeft",
        "AltRight",
        "MetaLeft",
        "MetaRight",
        "ContextMenu",
        "Insert",
        "Delete",
        "End",
        "PageUp",
        "PageDown",
        "F1",
        "F2",
        "F3",
        "F4",
        "F5",
        "F6",
        "F7",
        "F8",
        "F9",
        "F10",
        "F11",
        "F12",
        "Numpad0",
        "Numpad1",
        "Numpad2",
        "Numpad3",
        "Numpad4",
        "Numpad5",
        "Numpad6",
        "Numpad7",
        "Numpad8",
        "Numpad9",
        "NumpadAdd",
        "NumpadSubtract",
        "NumpadMultiply",
        "NumpadDivide",
        "NumpadDecimal",
        "NumpadEnter",
        "NumLock",
        "ScrollLock",
        "PrintScreen",
        "Pause",
        "F13",
        "F14",
        "F15",
        "F16",
        "F17",
        "F18",
        "F19",
        "F20",
        "F21",
        "F22",
        "F23",
        "F24",
    ];
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HostPointerInput {
    pub surface_id: u64,
    pub target_window: i64,
    pub source: u8,
    pub phase: u8,
    pub pointer_id: u32,
    pub x: i32,
    pub y: i32,
    pub coordinate_width: u32,
    pub coordinate_height: u32,
    pub button: u32,
    pub position: [f64; 2],
    pub delta: [f64; 2],
    pub buttons: u32,
    pub wheel_horizontal: i32,
    pub wheel_vertical: i32,
    pub timestamp_ms: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HostInputEvent {
    Key {
        code: KeyCode,
        scan_code: u16,
        virtual_key: u16,
        pressed: bool,
        repeat: bool,
        extended: bool,
        target_window: i64,
        timestamp_ms: u32,
        sequence: u32,
    },
    Pointer(HostPointerInput),
    MouseButton {
        button: u8,
        pressed: bool,
        timestamp_ms: u32,
    },
    MouseMotion {
        dx: f64,
        dy: f64,
    },
    Wheel {
        horizontal: i32,
        vertical: i32,
    },
    FocusLost,
}
