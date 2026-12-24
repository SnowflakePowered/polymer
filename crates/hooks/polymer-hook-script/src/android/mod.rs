//! The hook API's Android additions: `Hook.java`, which calls into the emulator's Java code through
//! its own class loader, and `Hook.input`, which delivers the session's virtual pads as Android
//! keycodes and axes, the vocabulary of an Android emulator's own input entry points, and
//! `Hook.sensors`, which hands the guest a player's motion in place of the device's own.

mod sensors;

use crate::{
    Scripts,
    engine::{Engine, Held},
    native::{Address, Kind, Words},
};
use dashmap::DashMap;
use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JClass, JObject, JString, JValue, JValueOwned},
    signature::{JavaType, Primitive, ReturnType},
};
use polymer_hook_input::HookInput;
use polymer_ipc::input::InputMessage;
use polymer_jni::Jvm;
use polymer_protocol::input::{GamepadButton, GamepadReport, KeyCode, PointerKind, PointerReport};
use rquickjs::{BigInt, Ctx, Exception, FromJs, Function, Object, Value, function::Rest};
use std::{
    path::Path,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    thread,
};

static JAVA: OnceLock<Java> = OnceLock::new();
static INPUT: OnceLock<Mutex<Vec<Held>>> = OnceLock::new();
static HUB: OnceLock<Option<std::sync::Arc<HookInput>>> = OnceLock::new();

impl Scripts {
    /// Starts the scripts in `directory` inside an Android guest, whose Java classes `loader` loads.
    pub fn start_android(vm: JavaVM, loader: GlobalRef, session: &str, directory: &Path) {
        polymer_hook::config::set_session(session);
        let _ = JAVA.set(Java {
            vm,
            loader,
            classes: DashMap::new(),
            objects: DashMap::new(),
            next: AtomicU64::new(1),
        });
        Self::run(directory);
    }
}

struct Java {
    vm: JavaVM,
    loader: GlobalRef,
    classes: DashMap<String, GlobalRef>,
    /// The objects scripts hold, by the handle each was given.
    objects: DashMap<u64, GlobalRef>,
    next: AtomicU64,
}

pub(crate) struct Android;

impl Android {
    pub(crate) fn install<'js>(
        ctx: &Ctx<'js>,
        hook: &Object<'js>,
        engine: &'static Engine,
    ) -> rquickjs::Result<()> {
        let java = Object::new(ctx.clone())?;
        java.set(
            "call",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>,
                 target: Value<'js>,
                 method: String,
                 signature: String,
                 Rest(args): Rest<Value<'js>>| {
                    Java::with(&ctx, |java, env| {
                        java.call(&ctx, env, &target, &method, &signature, &args)
                    })
                },
            )?,
        )?;
        java.set(
            "field",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, target: Value<'js>, name: String, signature: String| {
                    Java::with(&ctx, |java, env| {
                        java.field(&ctx, env, &target, &name, &signature)
                    })
                },
            )?,
        )?;
        java.set(
            "native",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>,
                 address: Address,
                 signature: String,
                 Rest(args): Rest<Value<'js>>| {
                    Java::with(&ctx, |java, env| {
                        if address.0 == 0 {
                            return Err("null is no function's address".into());
                        }
                        java.native(&ctx, env, address.0, &signature, &args)
                    })
                },
            )?,
        )?;
        java.set(
            "release",
            Function::new(ctx.clone(), |object: Object<'js>| {
                if let (Some(java), Ok(handle)) = (JAVA.get(), object.get::<_, f64>("handle")) {
                    java.objects.remove(&(handle as u64));
                }
            })?,
        )?;
        hook.set("java", java)?;
        hook.set(
            "sensors",
            Function::new(ctx.clone(), sensors::Sensors::install)?,
        )?;
        hook.set(
            "input",
            Function::new(ctx.clone(), move |ctx: Ctx<'js>, handler: Function<'js>| {
                Input::subscribe(Held::new(engine, &ctx, handler.into_value()));
            })?,
        )?;
        Ok(())
    }
}

impl Java {
    /// Runs `f` with this thread attached to the VM, in a local reference frame of its own.
    fn with<'js>(
        ctx: &Ctx<'js>,
        f: impl FnOnce(&Self, &mut JNIEnv<'_>) -> Result<Value<'js>, String>,
    ) -> rquickjs::Result<Value<'js>> {
        let Some(java) = JAVA.get() else {
            return Err(Exception::throw_internal(
                ctx,
                "the Java bridge is not attached",
            ));
        };
        let mut result = None;
        let framed = java
            .vm
            .attach_current_thread_permanently()
            .map_err(|error| error.to_string())
            .and_then(|mut env| {
                env.with_local_frame(32, |env| -> jni::errors::Result<()> {
                    result =
                        Some(f(java, env).map_err(|error| Jvm::exception(env).unwrap_or(error)));
                    Ok(())
                })
                .map_err(|error| error.to_string())
            });
        match (framed, result) {
            (Ok(()), Some(Ok(value))) => Ok(value),
            (Ok(()), Some(Err(error))) | (Err(error), _) => {
                Err(Exception::throw_internal(ctx, &error))
            }
            (Ok(()), None) => Err(Exception::throw_internal(ctx, "the Java call did not run")),
        }
    }

    fn class<'local>(
        &self,
        env: &mut JNIEnv<'local>,
        name: &str,
    ) -> Result<JClass<'local>, String> {
        if let Some(class) = self.classes.get(name) {
            return env
                .new_local_ref(class.as_obj())
                .map(JClass::from)
                .map_err(|error| error.to_string());
        }
        let text = env
            .new_string(name.replace('/', "."))
            .map_err(|error| error.to_string())?;
        let class = env
            .call_method(
                &self.loader,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&text)],
            )
            .and_then(|class| class.l())
            .map_err(|error| error.to_string())?;
        self.classes.insert(
            name.to_owned(),
            env.new_global_ref(&class)
                .map_err(|error| error.to_string())?,
        );
        Ok(JClass::from(class))
    }

    /// The object `value` holds, as a local reference, or `None` when it holds none, such as a class name for a static member.
    fn target<'local>(
        &self,
        env: &mut JNIEnv<'local>,
        value: &Value<'_>,
    ) -> Result<Option<JObject<'local>>, String> {
        let Some(handle) = value
            .as_object()
            .and_then(|object| object.get::<_, f64>("handle").ok())
        else {
            return Ok(None);
        };
        let object = self
            .objects
            .get(&(handle as u64))
            .ok_or("the Java object was released")?;
        env.new_local_ref(object.as_obj())
            .map(Some)
            .map_err(|error| error.to_string())
    }

    fn call<'js>(
        &self,
        ctx: &Ctx<'js>,
        env: &mut JNIEnv<'_>,
        target: &Value<'js>,
        method: &str,
        signature: &str,
        args: &[Value<'js>],
    ) -> Result<Value<'js>, String> {
        let parsed = jni::signature::TypeSignature::from_str(signature)
            .map_err(|error| error.to_string())?;
        if parsed.args.len() != args.len() {
            return Err(format!(
                "{method}{signature} takes {} arguments, not {}",
                parsed.args.len(),
                args.len()
            ));
        }
        let owned = parsed
            .args
            .iter()
            .zip(args)
            .map(|(kind, value)| self.argument(ctx, env, kind, value))
            .collect::<Result<Vec<_>, _>>()?;
        let borrowed = owned.iter().map(JValueOwned::borrow).collect::<Vec<_>>();
        let result = match self.target(env, target)? {
            Some(object) => env.call_method(&object, method, signature, &borrowed),
            None => {
                let name = target
                    .as_string()
                    .and_then(|name| name.to_string().ok())
                    .ok_or("a Java target is a class name or an object")?;
                let class = self.class(env, &name)?;
                env.call_static_method(&class, method, signature, &borrowed)
            }
        }
        .map_err(|error| error.to_string())?;
        self.result(ctx, env, result, signature.ends_with(")Ljava/lang/String;"))
    }

    /// Calls the JNI function at `address` as a static native method of `signature`, with this
    /// thread's `JNIEnv` and no class. Native methods a release build strips from its Java
    /// declarations keep their JNI functions.
    fn native<'js>(
        &self,
        ctx: &Ctx<'js>,
        env: &mut JNIEnv<'_>,
        address: usize,
        signature: &str,
        args: &[Value<'js>],
    ) -> Result<Value<'js>, String> {
        let parsed = jni::signature::TypeSignature::from_str(signature)
            .map_err(|error| error.to_string())?;
        if parsed.args.len() != args.len() || args.len() > 6 {
            return Err(format!(
                "{signature} takes {} arguments, not {}; at most 6 reach a JNI function",
                parsed.args.len(),
                args.len()
            ));
        }
        let owned = parsed
            .args
            .iter()
            .zip(args)
            .map(|(kind, value)| self.argument(ctx, env, kind, value))
            .collect::<Result<Vec<_>, _>>()?;
        let mut words = Words::default();
        words.0[0] = env.get_raw() as usize;
        for (word, value) in words.0[2..].iter_mut().zip(&owned) {
            *word = match value {
                JValueOwned::Bool(value) => usize::from(*value),
                JValueOwned::Byte(value) => *value as isize as usize,
                JValueOwned::Char(value) => usize::from(*value),
                JValueOwned::Short(value) => *value as isize as usize,
                JValueOwned::Int(value) => *value as isize as usize,
                JValueOwned::Long(value) => *value as usize,
                JValueOwned::Object(object) => object.as_raw() as usize,
                JValueOwned::Float(_) | JValueOwned::Double(_) | JValueOwned::Void => {
                    return Err(
                        "a JNI function takes no float, double or void argument here".into(),
                    );
                }
            };
        }
        let word = unsafe { words.call(address) };
        if env.exception_check().unwrap_or(false) {
            return Err("the JNI function threw".into());
        }
        let result = match parsed.ret {
            ReturnType::Primitive(Primitive::Void) => JValueOwned::Void,
            ReturnType::Primitive(Primitive::Boolean) => JValueOwned::Bool(word as u8),
            ReturnType::Primitive(Primitive::Byte) => JValueOwned::Byte(word as i8),
            ReturnType::Primitive(Primitive::Char) => JValueOwned::Char(word as u16),
            ReturnType::Primitive(Primitive::Short) => JValueOwned::Short(word as i16),
            ReturnType::Primitive(Primitive::Int) => JValueOwned::Int(word as i32),
            ReturnType::Primitive(Primitive::Long) => JValueOwned::Long(word as i64),
            ReturnType::Primitive(Primitive::Float | Primitive::Double) => {
                return Err("a JNI function returns no float or double here".into());
            }
            ReturnType::Object | ReturnType::Array => {
                JValueOwned::Object(unsafe { JObject::from_raw(word as jni::sys::jobject) })
            }
        };
        drop(owned);
        self.result(ctx, env, result, signature.ends_with(")Ljava/lang/String;"))
    }

    fn field<'js>(
        &self,
        ctx: &Ctx<'js>,
        env: &mut JNIEnv<'_>,
        target: &Value<'js>,
        name: &str,
        signature: &str,
    ) -> Result<Value<'js>, String> {
        let result = match self.target(env, target)? {
            Some(object) => env.get_field(&object, name, signature),
            None => {
                let class_name = target
                    .as_string()
                    .and_then(|name| name.to_string().ok())
                    .ok_or("a Java target is a class name or an object")?;
                let class = self.class(env, &class_name)?;
                env.get_static_field(&class, name, signature)
            }
        }
        .map_err(|error| error.to_string())?;
        self.result(ctx, env, result, signature == "Ljava/lang/String;")
    }

    fn argument<'js, 'local>(
        &self,
        ctx: &Ctx<'js>,
        env: &mut JNIEnv<'local>,
        kind: &JavaType,
        value: &Value<'js>,
    ) -> Result<JValueOwned<'local>, String> {
        let number = || {
            value
                .as_number()
                .or_else(|| value.as_bool().map(f64::from))
                .unwrap_or_default()
        };
        Ok(match kind {
            JavaType::Primitive(Primitive::Boolean) => {
                JValueOwned::Bool(u8::from(value.as_bool().unwrap_or(number() != 0.0)))
            }
            JavaType::Primitive(Primitive::Byte) => JValueOwned::Byte(number() as i8),
            JavaType::Primitive(Primitive::Char) => JValueOwned::Char(number() as u16),
            JavaType::Primitive(Primitive::Short) => JValueOwned::Short(number() as i16),
            JavaType::Primitive(Primitive::Int) => JValueOwned::Int(number() as i32),
            JavaType::Primitive(Primitive::Long) => JValueOwned::Long(Kind::word(value) as i64),
            JavaType::Primitive(Primitive::Float) => JValueOwned::Float(number() as f32),
            JavaType::Primitive(Primitive::Double) => JValueOwned::Double(number()),
            JavaType::Primitive(Primitive::Void) | JavaType::Method(_) => {
                return Err("a Java argument cannot be void".into());
            }
            _ if value.is_null() || value.is_undefined() => JValueOwned::Object(JObject::null()),
            JavaType::Object(class) if class == "java/lang/String" && value.is_string() => {
                let text = value
                    .as_string()
                    .and_then(|text| text.to_string().ok())
                    .unwrap_or_default();
                JValueOwned::Object(
                    env.new_string(text)
                        .map_err(|error| error.to_string())?
                        .into(),
                )
            }
            JavaType::Array(element) if value.is_array() => {
                let values =
                    Vec::<f64>::from_js(ctx, value.clone()).map_err(|error| error.to_string())?;
                let length = values.len() as i32;
                let array: JObject = match **element {
                    JavaType::Primitive(Primitive::Int) => {
                        let array = env
                            .new_int_array(length)
                            .map_err(|error| error.to_string())?;
                        let values = values.iter().map(|&value| value as i32).collect::<Vec<_>>();
                        env.set_int_array_region(&array, 0, &values)
                            .map_err(|error| error.to_string())?;
                        array.into()
                    }
                    JavaType::Primitive(Primitive::Float) => {
                        let array = env
                            .new_float_array(length)
                            .map_err(|error| error.to_string())?;
                        let values = values.iter().map(|&value| value as f32).collect::<Vec<_>>();
                        env.set_float_array_region(&array, 0, &values)
                            .map_err(|error| error.to_string())?;
                        array.into()
                    }
                    _ => return Err("only int[] and float[] arrays convert from JavaScript".into()),
                };
                JValueOwned::Object(array)
            }
            JavaType::Object(_) | JavaType::Array(_) => JValueOwned::Object(
                self.target(env, value)?
                    .ok_or("a Java object argument takes an object from Hook.java")?,
            ),
        })
    }

    fn result<'js>(
        &self,
        ctx: &Ctx<'js>,
        env: &mut JNIEnv<'_>,
        value: JValueOwned<'_>,
        string: bool,
    ) -> Result<Value<'js>, String> {
        let ctx = ctx.clone();
        Ok(match value {
            JValueOwned::Void => Value::new_undefined(ctx),
            JValueOwned::Bool(flag) => Value::new_bool(ctx, flag != 0),
            JValueOwned::Byte(number) => Value::new_int(ctx, number.into()),
            JValueOwned::Char(number) => Value::new_int(ctx, number.into()),
            JValueOwned::Short(number) => Value::new_int(ctx, number.into()),
            JValueOwned::Int(number) => Value::new_int(ctx, number),
            JValueOwned::Long(number) => BigInt::from_i64(ctx, number)
                .map_err(|error| error.to_string())?
                .into_value(),
            JValueOwned::Float(number) => Value::new_number(ctx, number.into()),
            JValueOwned::Double(number) => Value::new_number(ctx, number),
            JValueOwned::Object(object) if object.is_null() => Value::new_null(ctx),
            JValueOwned::Object(object) if string => {
                let text = String::from(
                    env.get_string(&JString::from(object))
                        .map_err(|error| error.to_string())?,
                );
                rquickjs::String::from_str(ctx, &text)
                    .map_err(|error| error.to_string())?
                    .into_value()
            }
            JValueOwned::Object(object) => self.object(&ctx, env, object)?,
        })
    }

    /// Keeps `object` alive for the script, as `{ handle }` holding its global reference.
    fn object<'js>(
        &self,
        ctx: &Ctx<'js>,
        env: &mut JNIEnv<'_>,
        object: JObject<'_>,
    ) -> Result<Value<'js>, String> {
        let global = env
            .new_global_ref(object)
            .map_err(|error| error.to_string())?;
        let handle = self.next.fetch_add(1, Ordering::Relaxed);
        self.objects.insert(handle, global);
        let value = Object::new(ctx.clone()).map_err(|error| error.to_string())?;
        value
            .set("handle", handle as f64)
            .map_err(|error| error.to_string())?;
        Ok(value.into_value())
    }
}

/// Turns the session's virtual pads into Android input events for the scripts' handlers.
struct Input {
    hub: std::sync::Arc<HookInput>,
    previous: [Option<GamepadReport>; Self::PLAYERS],
    pointers: [PointerReport; Self::PLAYERS],
}

enum Event {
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

    fn subscribe(handler: Held) {
        let mut started = false;
        let handlers = INPUT.get_or_init(|| {
            started = true;
            Mutex::new(Vec::new())
        });
        handlers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(handler);
        if !started {
            return;
        }
        let Some(hub) = Self::hub() else {
            tracing::warn!("Hook.input has no session to read");
            return;
        };
        let input = Self {
            hub,
            previous: [None; Self::PLAYERS],
            pointers: [PointerReport::default(); Self::PLAYERS],
        };
        let _ = thread::Builder::new()
            .name("polymer-hook-input".into())
            .spawn(move || input.run());
    }

    /// The session's input, which `Hook.input` and `Hook.sensors` share.
    fn hub() -> Option<std::sync::Arc<HookInput>> {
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
            }
            if !events.is_empty() {
                Self::deliver(&events);
            }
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

    fn deliver(events: &[Event]) {
        let Some(handlers) = INPUT.get() else {
            return;
        };
        for handler in handlers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
        {
            handler.engine().enter(|ctx| {
                for event in events {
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
