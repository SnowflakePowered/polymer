use crate::engine::Held;
use polymer_hook_input::{
    HookInput,
    script::{ControlEvent, Definition, Mapping},
};
use polymer_ipc::input::InputMessage;
use polymer_protocol::input::{GamepadButton, GamepadReport, KeyCode, PointerKind, PointerReport};
use rquickjs::{Ctx, Exception, Function, Object, Value};
use std::{
    sync::{Arc, Mutex, OnceLock},
    thread,
};

static INPUT: OnceLock<Mutex<Vec<Arc<Subscription>>>> = OnceLock::new();
static HUB: OnceLock<Option<Arc<HookInput>>> = OnceLock::new();

struct Subscription {
    handler: Held,
    mapping: Option<Mutex<Mapping>>,
}

struct Sample {
    layout: Option<String>,
    report: Option<GamepadReport>,
    pointer: [f32; 2],
}

/// Turns the session's virtual pads into Android input events for the scripts' handlers.
pub(super) struct Input {
    hub: std::sync::Arc<HookInput>,
    previous: [Option<GamepadReport>; Self::PLAYERS],
    pointers: [PointerReport; Self::PLAYERS],
}

enum Event {
    Control(ControlEvent),
    Button {
        player: usize,
        key_code: i32,
        down: bool,
    },
    Axis {
        player: usize,
        axis: i32,
        value: f32,
    },
    Pointer {
        player: usize,
        x: f32,
        y: f32,
    },
    Touch {
        surface: u32,
        x: f32,
        y: f32,
        down: bool,
    },
    Key {
        code: String,
        key_code: i32,
        down: bool,
    },
}

impl Input {
    const PLAYERS: usize = 8;

    pub(super) fn subscribe<'js>(
        ctx: &Ctx<'js>,
        handler: Held,
        definition: Option<Object<'js>>,
    ) -> rquickjs::Result<()> {
        let mapping = definition
            .map(|definition| {
                let json = ctx
                    .json_stringify(definition)?
                    .ok_or_else(|| Exception::throw_type(ctx, "hook input must be serializable"))?
                    .to_string()?;
                Definition::from_json(&json).map_err(|error| Exception::throw_type(ctx, &error))
            })
            .transpose()?
            .map(Mapping::new)
            .map(Mutex::new);
        let hub = Self::hub()
            .ok_or_else(|| Exception::throw_internal(ctx, "Hook.input has no session to read"))?;
        let mut started = false;
        let handlers = INPUT.get_or_init(|| {
            started = true;
            Mutex::new(Vec::new())
        });
        handlers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(Arc::new(Subscription { handler, mapping }));
        if !started {
            return Ok(());
        }
        let input = Self {
            hub,
            previous: [None; Self::PLAYERS],
            pointers: [PointerReport::default(); Self::PLAYERS],
        };
        thread::Builder::new()
            .name("polymer-hook-input".into())
            .spawn(move || input.run())
            .map_err(|error| Exception::throw_internal(ctx, &error.to_string()))?;
        Ok(())
    }

    /// The session's input, which `Hook.input` and `Hook.sensors` share.
    pub(super) fn hub() -> Option<std::sync::Arc<HookInput>> {
        HUB.get_or_init(|| {
            polymer_hook::config::session()
                .ok()
                .map(|session| HookInput::start(&session))
        })
        .clone()
    }

    fn keycode(button: GamepadButton) -> Option<i32> {
        let code = match button {
            GamepadButton::A => ndk_sys::AKEYCODE_BUTTON_A,
            GamepadButton::B => ndk_sys::AKEYCODE_BUTTON_B,
            GamepadButton::X => ndk_sys::AKEYCODE_BUTTON_X,
            GamepadButton::Y => ndk_sys::AKEYCODE_BUTTON_Y,
            GamepadButton::L => ndk_sys::AKEYCODE_BUTTON_L1,
            GamepadButton::R => ndk_sys::AKEYCODE_BUTTON_R1,
            GamepadButton::LeftStick => ndk_sys::AKEYCODE_BUTTON_THUMBL,
            GamepadButton::RightStick => ndk_sys::AKEYCODE_BUTTON_THUMBR,
            GamepadButton::Start => ndk_sys::AKEYCODE_BUTTON_START,
            GamepadButton::Select => ndk_sys::AKEYCODE_BUTTON_SELECT,
            GamepadButton::Guide => ndk_sys::AKEYCODE_BUTTON_MODE,
            GamepadButton::DpadUp => ndk_sys::AKEYCODE_DPAD_UP,
            GamepadButton::DpadDown => ndk_sys::AKEYCODE_DPAD_DOWN,
            GamepadButton::DpadLeft => ndk_sys::AKEYCODE_DPAD_LEFT,
            GamepadButton::DpadRight => ndk_sys::AKEYCODE_DPAD_RIGHT,
            _ => return None,
        };
        Some(code as i32)
    }

    /// The Android keycode of `code`, or `AKEYCODE_UNKNOWN` when Android has none.
    fn key(code: KeyCode) -> i32 {
        let name = code.as_str();
        let suffix = |prefix: &str, valid: fn(&u8) -> bool| {
            name.strip_prefix(prefix)
                .and_then(|rest| match rest.as_bytes() {
                    [character] if valid(character) => Some(*character),
                    _ => None,
                })
        };
        if let Some(letter) = suffix("Key", u8::is_ascii_uppercase) {
            return ndk_sys::AKEYCODE_A as i32 + i32::from(letter - b'A');
        }
        if let Some(digit) = suffix("Digit", u8::is_ascii_digit) {
            return ndk_sys::AKEYCODE_0 as i32 + i32::from(digit - b'0');
        }
        if let Some(digit) = suffix("Numpad", u8::is_ascii_digit) {
            return ndk_sys::AKEYCODE_NUMPAD_0 as i32 + i32::from(digit - b'0');
        }
        if let Some(number) = name
            .strip_prefix('F')
            .and_then(|rest| rest.parse::<i32>().ok())
            .filter(|number| (1..=12).contains(number))
        {
            return ndk_sys::AKEYCODE_F1 as i32 + number - 1;
        }
        (match name {
            "Escape" => ndk_sys::AKEYCODE_ESCAPE,
            "Enter" => ndk_sys::AKEYCODE_ENTER,
            "Space" => ndk_sys::AKEYCODE_SPACE,
            "Tab" => ndk_sys::AKEYCODE_TAB,
            "Backspace" => ndk_sys::AKEYCODE_DEL,
            "Period" => ndk_sys::AKEYCODE_PERIOD,
            "ArrowUp" => ndk_sys::AKEYCODE_DPAD_UP,
            "ArrowDown" => ndk_sys::AKEYCODE_DPAD_DOWN,
            "ArrowLeft" => ndk_sys::AKEYCODE_DPAD_LEFT,
            "ArrowRight" => ndk_sys::AKEYCODE_DPAD_RIGHT,
            "ShiftLeft" => ndk_sys::AKEYCODE_SHIFT_LEFT,
            "ShiftRight" => ndk_sys::AKEYCODE_SHIFT_RIGHT,
            "ControlLeft" => ndk_sys::AKEYCODE_CTRL_LEFT,
            "ControlRight" => ndk_sys::AKEYCODE_CTRL_RIGHT,
            "AltLeft" => ndk_sys::AKEYCODE_ALT_LEFT,
            "AltRight" => ndk_sys::AKEYCODE_ALT_RIGHT,
            _ => ndk_sys::AKEYCODE_UNKNOWN,
        }) as i32
    }

    fn run(mut self) {
        let mut seen = 0;
        loop {
            seen = self.hub.wait_change(seen);
            let mut events = Vec::new();
            for message in self.hub.host().drain() {
                match message {
                    InputMessage::HostKey(key) => {
                        let code = KeyCode::from_wire(key.code);
                        events.push(Event::Key {
                            code: code.as_str().to_owned(),
                            key_code: Self::key(code),
                            down: key.pressed,
                        });
                    }
                    InputMessage::HostPointer(pointer) if pointer.coordinate_width != 0 => {
                        events.push(Event::Touch {
                            surface: pointer.surface_id as u32,
                            x: pointer.position[0],
                            y: pointer.position[1],
                            down: pointer.buttons & 1 != 0,
                        });
                    }
                    _ => {}
                }
            }
            let layouts = self
                .hub
                .topology()
                .document()
                .ports
                .iter()
                .map(|port| (port.player, port.layout.clone()))
                .collect::<std::collections::BTreeMap<_, _>>();
            let mut samples = Vec::new();
            for player in 0..Self::PLAYERS {
                let current = self
                    .hub
                    .mapped(player as u8)
                    .or_else(|| self.hub.raw(player as u8).map(|raw| raw.gamepad));
                let previous = self.previous[player].unwrap_or_default();
                let report = current.unwrap_or_default();
                if report != previous {
                    Self::changes(player, &previous, &report, &mut events);
                }
                self.previous[player] = current;
                let pointer = self
                    .hub
                    .resolved(player as u8)
                    .map(|state| state.pointer)
                    .unwrap_or_default();
                if pointer != self.pointers[player] && pointer.kind != PointerKind::None {
                    let axis = |value: i16| f32::from(value) / f32::from(i16::MAX);
                    events.push(Event::Pointer {
                        player,
                        x: axis(pointer.position[0]),
                        y: -axis(pointer.position[1]),
                    });
                    self.pointers[player] = pointer;
                }
                samples.push(Sample {
                    layout: layouts.get(&(player as u8)).cloned(),
                    report: current
                        .filter(|_| self.hub.connected() && layouts.contains_key(&(player as u8))),
                    pointer: if pointer.kind == PointerKind::None {
                        [0.0; 2]
                    } else {
                        [
                            f32::from(pointer.position[0]) / f32::from(i16::MAX),
                            -f32::from(pointer.position[1]) / f32::from(i16::MAX),
                        ]
                    },
                });
            }
            Self::deliver(&events, &samples);
        }
    }

    fn changes(
        player: usize,
        previous: &GamepadReport,
        report: &GamepadReport,
        events: &mut Vec<Event>,
    ) {
        for button in GamepadButton::ALL {
            let down = report.buttons & button.mask() != 0;
            if down != (previous.buttons & button.mask() != 0)
                && let Some(key_code) = Self::keycode(button)
            {
                events.push(Event::Button {
                    player,
                    key_code,
                    down,
                });
            }
        }
        let stick = |value: i16| f32::from(value) / f32::from(i16::MAX);
        let trigger = |value: u16| f32::from(value) / f32::from(u16::MAX);
        let axes = [
            (
                ndk_sys::AMOTION_EVENT_AXIS_X,
                previous.left_stick[0] != report.left_stick[0],
                stick(report.left_stick[0]),
            ),
            (
                ndk_sys::AMOTION_EVENT_AXIS_Y,
                previous.left_stick[1] != report.left_stick[1],
                stick(report.left_stick[1]),
            ),
            (
                ndk_sys::AMOTION_EVENT_AXIS_Z,
                previous.right_stick[0] != report.right_stick[0],
                stick(report.right_stick[0]),
            ),
            (
                ndk_sys::AMOTION_EVENT_AXIS_RZ,
                previous.right_stick[1] != report.right_stick[1],
                stick(report.right_stick[1]),
            ),
            (
                ndk_sys::AMOTION_EVENT_AXIS_LTRIGGER,
                previous.left_trigger != report.left_trigger,
                trigger(report.left_trigger),
            ),
            (
                ndk_sys::AMOTION_EVENT_AXIS_RTRIGGER,
                previous.right_trigger != report.right_trigger,
                trigger(report.right_trigger),
            ),
        ];
        for (axis, changed, value) in axes {
            if changed {
                events.push(Event::Axis {
                    player,
                    axis: axis as i32,
                    value,
                });
            }
        }
    }

    fn deliver(events: &[Event], samples: &[Sample]) {
        let Some(handlers) = INPUT.get() else {
            return;
        };
        let handlers = handlers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        for subscription in handlers {
            let mapped = subscription.mapping.as_ref().map(|mapping| {
                let mut mapping = mapping
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                samples
                    .iter()
                    .enumerate()
                    .flat_map(|(player, sample)| {
                        mapping.update(
                            player as u8,
                            sample.layout.as_deref(),
                            sample.report.as_ref(),
                            sample.pointer,
                        )
                    })
                    .map(Event::Control)
                    .collect::<Vec<_>>()
            });
            let selected = events
                .iter()
                .filter(|event| {
                    mapped.is_none()
                        || matches!(
                            event,
                            Event::Key { .. } | Event::Touch { .. } | Event::Pointer { .. }
                        )
                })
                .chain(mapped.iter().flatten());
            let handler = &subscription.handler;
            handler.engine().enter(|ctx| {
                for event in selected {
                    let result = handler.get(ctx).and_then(|handler| {
                        Function::from_value(handler)?
                            .call::<_, Value>((Self::object(ctx, event)?,))
                    });
                    handler.engine().report(ctx, result);
                }
            });
        }
    }

    fn object<'js>(ctx: &Ctx<'js>, event: &Event) -> rquickjs::Result<Object<'js>> {
        let object = Object::new(ctx.clone())?;
        match event {
            Event::Control(event) => {
                object.set("kind", "control")?;
                object.set("player", event.player)?;
                object.set("group", event.destination.group.as_str())?;
                object.set("id", event.destination.id)?;
                if let Some(component) = &event.destination.component {
                    object.set("component", component.as_str())?;
                }
                object.set("value", f64::from(event.value))?;
                object.set("down", event.value > 0.0)?;
            }
            Event::Button {
                player,
                key_code,
                down,
            } => {
                object.set("kind", "button")?;
                object.set("player", *player)?;
                object.set("keyCode", *key_code)?;
                object.set("down", *down)?;
            }
            Event::Axis {
                player,
                axis,
                value,
            } => {
                object.set("kind", "axis")?;
                object.set("player", *player)?;
                object.set("axis", *axis)?;
                object.set("value", f64::from(*value))?;
            }
            Event::Pointer { player, x, y } => {
                object.set("kind", "pointer")?;
                object.set("player", *player)?;
                object.set("x", f64::from(*x))?;
                object.set("y", f64::from(*y))?;
            }
            Event::Touch {
                surface,
                x,
                y,
                down,
            } => {
                object.set("kind", "touch")?;
                object.set("surface", *surface)?;
                object.set("x", f64::from(*x))?;
                object.set("y", f64::from(*y))?;
                object.set("down", *down)?;
            }
            Event::Key {
                code,
                key_code,
                down,
            } => {
                object.set("kind", "key")?;
                object.set("code", code.as_str())?;
                object.set("keyCode", *key_code)?;
                object.set("down", *down)?;
            }
        }
        Ok(object)
    }
}
