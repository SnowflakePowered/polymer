use crate::Logcat;
use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JClass, JObject, JString, JValue},
};
use polymer_hook_input::HookInput;
use polymer_protocol::input::{GamepadButton, GamepadReport};
use std::{sync::Arc, thread, time::Duration};

/// Turns the session's virtual pads into Android keycodes and axes, the
/// emulator-native vocabulary, for the Java adapter that calls the
/// emulator's own input entry points.
struct Input {
    hub: Arc<HookInput>,
    adapter: GlobalRef,
    previous: [Option<GamepadReport>; Self::PLAYERS],
}

impl Input {
    const PLAYERS: usize = 8;
    const POLL: Duration = Duration::from_millis(1);
    const AXIS_X: i32 = 0;
    const AXIS_Y: i32 = 1;
    const AXIS_Z: i32 = 11;
    const AXIS_RZ: i32 = 14;
    const AXIS_LTRIGGER: i32 = 17;
    const AXIS_RTRIGGER: i32 = 18;

    fn keycode(button: GamepadButton) -> Option<i32> {
        Some(match button {
            GamepadButton::A => 96,
            GamepadButton::B => 97,
            GamepadButton::X => 99,
            GamepadButton::Y => 100,
            GamepadButton::L => 102,
            GamepadButton::R => 103,
            GamepadButton::LeftStick => 106,
            GamepadButton::RightStick => 107,
            GamepadButton::Start => 108,
            GamepadButton::Select => 109,
            GamepadButton::Guide => 110,
            GamepadButton::DpadUp => 19,
            GamepadButton::DpadDown => 20,
            GamepadButton::DpadLeft => 21,
            GamepadButton::DpadRight => 22,
            _ => return None,
        })
    }

    fn run(mut self, vm: JavaVM) {
        let Ok(mut env) = vm.attach_current_thread_permanently() else {
            return;
        };
        loop {
            for player in 0..Self::PLAYERS {
                let current = self
                    .hub
                    .mapped(player as u8)
                    .or_else(|| self.hub.raw(player as u8).map(|raw| raw.gamepad));
                let previous = self.previous[player].unwrap_or_default();
                let report = current.unwrap_or_default();
                if report != previous {
                    if let Err(error) = self.deliver(&mut env, player as i32, &previous, &report) {
                        Logcat::info(&format!("input delivery failed: {error}"));
                        let _ = env.exception_clear();
                    }
                }
                self.previous[player] = current;
            }
            thread::sleep(Self::POLL);
        }
    }

    fn deliver(&self, env: &mut JNIEnv, player: i32, previous: &GamepadReport, report: &GamepadReport) -> jni::errors::Result<()> {
        for button in GamepadButton::ALL {
            let down = report.buttons & button.mask() != 0;
            if down == (previous.buttons & button.mask() != 0) {
                continue;
            }
            if let Some(keycode) = Self::keycode(button) {
                env.call_method(&self.adapter, "button", "(IIZ)V", &[JValue::Int(player), JValue::Int(keycode), JValue::Bool(down.into())])?;
            }
        }
        let stick = |value: i16| f32::from(value) / f32::from(i16::MAX);
        let trigger = |value: u16| f32::from(value) / f32::from(u16::MAX);
        let axes = [
            (Self::AXIS_X, previous.left_stick[0] != report.left_stick[0], stick(report.left_stick[0])),
            (Self::AXIS_Y, previous.left_stick[1] != report.left_stick[1], stick(report.left_stick[1])),
            (Self::AXIS_Z, previous.right_stick[0] != report.right_stick[0], stick(report.right_stick[0])),
            (Self::AXIS_RZ, previous.right_stick[1] != report.right_stick[1], stick(report.right_stick[1])),
            (Self::AXIS_LTRIGGER, previous.left_trigger != report.left_trigger, trigger(report.left_trigger)),
            (Self::AXIS_RTRIGGER, previous.right_trigger != report.right_trigger, trigger(report.right_trigger)),
        ];
        for (axis, changed, value) in axes {
            if changed {
                env.call_method(&self.adapter, "axis", "(IIF)V", &[JValue::Int(player), JValue::Int(axis), JValue::Float(value)])?;
            }
        }
        Ok(())
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_guest_GuestInput_listen(mut env: JNIEnv, _class: JClass, session: JString, adapter: JObject) {
    let (Ok(session), Ok(adapter), Ok(vm)) = (env.get_string(&session), env.new_global_ref(adapter), env.get_java_vm()) else {
        Logcat::info("input listener could not start");
        return;
    };
    let input = Input {
        hub: HookInput::start(&String::from(session)),
        adapter,
        previous: [None; Input::PLAYERS],
    };
    let _ = thread::Builder::new().name("polymer-input".into()).spawn(move || input.run(vm));
}
