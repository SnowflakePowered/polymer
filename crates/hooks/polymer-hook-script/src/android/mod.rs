//! The hook API's Android additions: `Hook.java`, which calls into the emulator's Java code through
//! its own class loader, and `Hook.input`, which delivers the session's virtual pads as Android
//! keycodes and axes, the vocabulary of an Android emulator's own input entry points, and
//! `Hook.sensors`, which hands the guest a player's motion in place of the device's own.

mod input;
mod rumble;
mod sensors;

use input::Input;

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
use polymer_jni::Jvm;
use rquickjs::{
    BigInt, Ctx, Exception, FromJs, Function, Object, Value,
    function::{Opt, Rest},
};
use std::{
    path::Path,
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

static JAVA: OnceLock<Java> = OnceLock::new();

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
            "rumble",
            Function::new(ctx.clone(), rumble::Rumble::install)?,
        )?;
        hook.set(
            "pollRumble",
            Function::new(
                ctx.clone(),
                move |ctx: Ctx<'js>, count: u8, reader: Function<'js>| {
                    rumble::Rumble::poll(count, Held::new(engine, &ctx, reader.into_value()))
                },
            )?,
        )?;
        hook.set(
            "sensors",
            Function::new(ctx.clone(), sensors::Sensors::install)?,
        )?;
        hook.set(
            "input",
            Function::new(
                ctx.clone(),
                move |ctx: Ctx<'js>,
                      handler: Function<'js>,
                      definition: Opt<Option<Object<'js>>>| {
                    Input::subscribe(
                        &ctx,
                        Held::new(engine, &ctx, handler.into_value()),
                        definition.0.flatten(),
                    )
                },
            )?,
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
