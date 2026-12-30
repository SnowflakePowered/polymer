use super::{Input, Java};
use crate::{engine::Held, platform::Platform};
use jni::sys::{JNIEnv, jclass, jmethodID, va_list};
use polymer_hook_input::HookInput;
use polymer_protocol::input::{Capabilities, Feedback};
use rquickjs::{Ctx, Function, Value};
use std::{
    sync::{Arc, OnceLock},
    thread,
    time::{Duration, Instant},
};

static RUMBLE: OnceLock<Rumble> = OnceLock::new();

type Call = unsafe extern "system" fn(*mut JNIEnv, jclass, jmethodID, va_list);

unsafe extern "C" {
    fn polymer_rumble_levels(args: va_list, levels: *mut i32);
}

pub(super) struct Rumble {
    hub: Arc<HookInput>,
    method: usize,
    duration_ms: u32,
    original: Call,
}

impl Rumble {
    fn routed(hub: &HookInput, player: u8) -> bool {
        hub.connected()
            && hub.capabilities(player).contains(Capabilities::RUMBLE)
            && !hub.topology().keyboard_mouse(player)
    }

    fn send(hub: &HookInput, player: u8, low: u8, high: u8, duration_ms: u32) -> bool {
        hub.send_feedback(
            player,
            Feedback::Rumble {
                low_frequency: u16::from(low) * 257,
                high_frequency: u16::from(high) * 257,
                duration_ms,
            },
        )
    }

    pub(super) fn poll(count: u8, reader: Held) -> bool {
        let Some(hub) = Input::hub() else {
            return false;
        };
        thread::Builder::new()
            .name("polymer-rumble".into())
            .spawn(move || {
                let mut last = vec![(0u16, Instant::now()); usize::from(count)];
                let mut idle = true;
                loop {
                    let players: Vec<_> = (0..count).filter(|&p| Self::routed(&hub, p)).collect();
                    if !players.is_empty() || !idle {
                        let levels = reader.engine().enter(|ctx| {
                            let result = reader.get(ctx).and_then(|value| {
                                Function::from_value(value)?.call::<_, Vec<u16>>((players.clone(),))
                            });
                            reader.engine().report(ctx, result)
                        });
                        let Some(levels) = levels else { break };
                        Self::update(&hub, &players, &levels, &mut last);
                    }
                    idle = players.is_empty();
                    thread::sleep(Duration::from_millis(if idle { 250 } else { 20 }));
                }
            })
            .is_ok()
    }

    fn update(hub: &HookInput, players: &[u8], levels: &[u16], last: &mut [(u16, Instant)]) {
        for (index, (previous, sent)) in last.iter_mut().enumerate() {
            let player = index as u8;
            if !players.contains(&player) {
                *previous = 0;
                continue;
            }
            let level = levels.get(index).copied().unwrap_or_default();
            if level == *previous && (level == 0 || sent.elapsed() < Duration::from_millis(200)) {
                continue;
            }
            let [low, high] = level.to_be_bytes();
            if Self::send(hub, player, low, high, 500) {
                *previous = level;
                *sent = Instant::now();
            }
        }
    }

    pub(super) fn install<'js>(
        ctx: Ctx<'js>,
        class: String,
        method: String,
        duration_ms: u32,
    ) -> rquickjs::Result<Value<'js>> {
        Java::with(&ctx, |java, env| {
            let class = java.class(env, &class)?;
            let method = env
                .get_static_method_id(class, method, "(III)V")
                .map_err(|error| error.to_string())?;
            let hub = Input::hub().ok_or("no input session")?;
            let slot = unsafe { &raw const (**env.get_raw()).CallStaticVoidMethodV };
            let original = unsafe { slot.read() }.ok_or("missing CallStaticVoidMethodV")?;
            RUMBLE
                .set(Self {
                    hub,
                    method: method.into_raw() as usize,
                    duration_ms,
                    original,
                })
                .map_err(|_| "rumble already registered")?;
            let patched = unsafe {
                Platform::patch(slot.cast_mut().cast(), Self::call as *const () as usize)
            };
            Ok(Value::new_bool(ctx.clone(), patched.is_some()))
        })
    }

    unsafe extern "system" fn call(
        env: *mut JNIEnv,
        class: jclass,
        method: jmethodID,
        args: va_list,
    ) {
        let rumble = RUMBLE.get().unwrap();
        if method as usize == rumble.method {
            let mut levels = [0; 3];
            unsafe { polymer_rumble_levels(args, levels.as_mut_ptr()) };
            let [player, low, high] = levels;
            if let Ok(player) = u8::try_from(player)
                && Self::routed(&rumble.hub, player)
                && Self::send(
                    &rumble.hub,
                    player,
                    low.clamp(0, 255) as u8,
                    high.clamp(0, 255) as u8,
                    rumble.duration_ms,
                )
            {
                return;
            }
        }
        unsafe { (rumble.original)(env, class, method, args) };
    }
}
