use super::{Input, Java};
use crate::platform::Platform;
use jni::sys::{JNIEnv, jclass, jmethodID, va_list};
use polymer_hook_input::HookInput;
use polymer_protocol::input::{Capabilities, Feedback};
use rquickjs::{Ctx, Value};
use std::sync::{Arc, OnceLock};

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
                && rumble.hub.connected()
                && rumble
                    .hub
                    .capabilities(player)
                    .contains(Capabilities::RUMBLE)
                && !rumble.hub.topology().keyboard_mouse(player)
                && rumble.hub.send_feedback(
                    player,
                    Feedback::Rumble {
                        low_frequency: low.clamp(0, 255) as u16 * 257,
                        high_frequency: high.clamp(0, 255) as u16 * 257,
                        duration_ms: rumble.duration_ms,
                    },
                )
            {
                return;
            }
        }
        unsafe { (rumble.original)(env, class, method, args) };
    }
}
