//! Login pages on Android, each in a `LoginActivity` of its own: winit has a single window there.

use super::{LoginCommand, LoginId, LoginRequest};
use crate::{android::Activity, app::UserEvent, window_manager::EventLoopProxy};
use dashmap::DashMap;
use jni::{
    JNIEnv,
    objects::{GlobalRef, JClass, JObject, JValue},
    sys::jboolean,
};
use polymer_jni::Jvm;
use raw_window_handle::{
    AndroidNdkWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle,
};
use std::{
    ptr::NonNull,
    sync::{
        LazyLock, OnceLock,
        atomic::{AtomicI32, Ordering},
    },
};
use wry::prelude::ndk::looper::ThreadLooper;

const CLASS: &str = "gg.polymer.frontend.login.LoginActivity";
const PACKAGE: &str = "gg/polymer/frontend/login";
/// The intent extra wry's activity takes its id from.
const ACTIVITY_ID: &str = "__wryActivityId";

static NEXT: AtomicI32 = AtomicI32::new(1);
static PENDING: LazyLock<DashMap<i32, LoginRequest>> = LazyLock::new(DashMap::new);
static PROXY: OnceLock<EventLoopProxy<UserEvent>> = OnceLock::new();

const _: () = wry::android_binding!(gg_polymer_frontend, login);

/// A login activity, which wry draws its webview into.
pub(crate) struct LoginActivity {
    id: i32,
    activity: GlobalRef,
    window_manager: GlobalRef,
}

impl LoginActivity {
    /// Starts a login activity for `request`, which gets its page once the activity exists.
    pub(crate) fn start(request: LoginRequest, proxy: EventLoopProxy<UserEvent>) {
        let _ = PROXY.set(proxy);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        PENDING.insert(id, request);
        let started = Activity::with_env(|env, activity| {
            let intent = Activity::intent(env, activity, CLASS)?;
            let key = env.new_string(ACTIVITY_ID)?;
            env.call_method(
                &intent,
                "putExtra",
                "(Ljava/lang/String;I)Landroid/content/Intent;",
                &[JValue::Object(&key), JValue::Int(id)],
            )?;
            env.call_method(
                activity,
                "startActivity",
                "(Landroid/content/Intent;)V",
                &[JValue::Object(&intent)],
            )?;
            Ok(())
        });
        if let Err(error) = started
            && let Some((_, request)) = PENDING.remove(&id)
        {
            let _ = request.reply.send(Err(error.to_string()));
        }
    }

    pub(crate) fn id(&self) -> LoginId {
        LoginId(self.id as u32 as u64)
    }

    /// Closes the activity; closing one that is already finishing does nothing.
    pub(crate) fn finish(&self) {
        let _ = Jvm::with(|env, _| {
            env.call_method(self.activity.as_obj(), "finish", "()V", &[])
                .map(drop)
        });
    }

    /// Readies wry for a new activity, and hands the activity its login page. An activity
    /// without one, such as one restored after the process died, closes.
    fn created(env: &mut JNIEnv, activity: &JObject) -> jni::errors::Result<()> {
        let id = env.call_method(activity, "getId", "()I", &[])?.i()?;
        let window_manager = env
            .call_method(
                activity,
                "getWindowManager",
                "()Landroid/view/WindowManager;",
                &[],
            )?
            .l()?;
        let window_manager = env.new_global_ref(window_manager)?;
        let global = env.new_global_ref(activity)?;
        let looper = ThreadLooper::for_thread().expect("activities are created on a looper thread");
        // SAFETY: onCreate runs on the activity's thread, whose looper this is.
        unsafe { wry::android_setup(PACKAGE, env.unsafe_clone(), &looper, global.clone()) };
        let request = PENDING.remove(&id).map(|(_, request)| request);
        match (request, PROXY.get()) {
            (Some(request), Some(proxy)) => {
                let login = Self {
                    id,
                    activity: global,
                    window_manager,
                };
                let _ = proxy.send_event(UserEvent::Login(LoginCommand::Opened(login, request)));
            }
            _ => {
                env.call_method(activity, "finish", "()V", &[])?;
            }
        }
        Ok(())
    }

    /// Closes the login of an activity that is going away for good.
    fn destroyed(env: &mut JNIEnv, activity: &JObject) -> jni::errors::Result<()> {
        if env
            .call_method(activity, "isChangingConfigurations", "()Z", &[])?
            .z()?
        {
            return Ok(());
        }
        let id = env.call_method(activity, "getId", "()I", &[])?.i()?;
        if let Some(proxy) = PROXY.get() {
            let _ = proxy.send_event(UserEvent::Login(LoginCommand::Close(LoginId(
                id as u32 as u64,
            ))));
        }
        Ok(())
    }
}

impl std::fmt::Debug for LoginActivity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("LoginActivity")
            .field(&self.id)
            .finish()
    }
}

/// wry reads the activity's WindowManager from the native window slot of an Android handle.
impl HasWindowHandle for LoginActivity {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let window_manager = NonNull::new(self.window_manager.as_obj().as_raw().cast())
            .ok_or(HandleError::Unavailable)?;
        let handle = RawWindowHandle::AndroidNdk(AndroidNdkWindowHandle::new(window_manager));
        // SAFETY: the global reference keeps the WindowManager alive as long as self.
        Ok(unsafe { WindowHandle::borrow_raw(handle) })
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_login_Rust_onCreate<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    activity: JObject<'local>,
) {
    if let Err(error) = LoginActivity::created(&mut env, &activity) {
        eprintln!("polymer: opening a login activity failed: {error}");
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_login_Rust_onDestroy<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    activity: JObject<'local>,
) {
    if let Err(error) = LoginActivity::destroyed(&mut env, &activity) {
        eprintln!("polymer: closing a login activity failed: {error}");
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_login_Rust_onFirstActivityCreate(
    _env: JNIEnv,
    _class: JClass,
) {
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_login_Rust_onStart(
    _env: JNIEnv,
    _class: JClass,
    _activity: JObject,
) {
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_login_Rust_onResume(
    _env: JNIEnv,
    _class: JClass,
    _activity: JObject,
) {
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_login_Rust_onPause(
    _env: JNIEnv,
    _class: JClass,
    _activity: JObject,
) {
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_login_Rust_onStop(
    _env: JNIEnv,
    _class: JClass,
    _activity: JObject,
) {
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_login_Rust_onWindowFocusChanged(
    _env: JNIEnv,
    _class: JClass,
    _activity: JObject,
    _focus: jboolean,
) {
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_login_Rust_onLowMemory(_env: JNIEnv, _class: JClass) {}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_login_Rust_onNewIntent(
    _env: JNIEnv,
    _class: JClass,
    _intent: JObject,
) {
}
