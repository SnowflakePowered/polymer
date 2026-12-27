use crate::polymer::{PolymerNotification, PolymerNotificationSender};
use polymer_jni::{
    JavaClass,
    jni::{
        JNIEnv,
        objects::{JClass, JString, JValue},
    },
};
use std::{io, sync::Mutex};
use tokio::sync::mpsc::WeakUnboundedSender;

static HOME: JavaClass = JavaClass::new("gg.polymer.frontend.system.Home");
static CLIENTS: Mutex<Vec<WeakUnboundedSender<PolymerNotification>>> = Mutex::new(Vec::new());

pub(crate) struct Home;

impl Home {
    pub(crate) fn subscribe(sender: &PolymerNotificationSender) {
        let mut clients = CLIENTS.lock().unwrap();
        clients.retain(|client| client.strong_count() > 0);
        clients.push(sender.downgrade());
    }

    pub(super) fn level(volume: bool, value: Option<f32>) -> io::Result<f32> {
        HOME.with(|env, context, class| {
            env.call_static_method(
                class,
                "level",
                "(Landroid/content/Context;ZF)F",
                &[
                    JValue::Object(context),
                    JValue::Bool(volume.into()),
                    JValue::Float(value.unwrap_or(-1.)),
                ],
            )?
            .f()
        })
    }

    pub(super) fn call(method: &str, args: &str) -> io::Result<String> {
        HOME.with(|env, context, class| {
            let method = env.new_string(method)?;
            let args = env.new_string(args)?;
            let result = env.call_static_method(class, "call",
                "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(context), JValue::Object(&method), JValue::Object(&args)])?.l()?;
            env.get_string(&JString::from(result)).map(String::from)
        })
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_system_Home_changed(
    mut env: JNIEnv,
    _class: JClass,
    json: JString,
) {
    let Ok(text) = env.get_string(&json).map(String::from) else {
        return;
    };
    let Ok(detail) = serde_json::from_str(&text) else {
        return;
    };
    let event = PolymerNotification::Android(detail);
    CLIENTS.lock().unwrap().retain(|client| {
        client
            .upgrade()
            .is_some_and(|sender| sender.send(event.clone()).is_ok())
    });
}
