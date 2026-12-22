use crate::{surface::Surface, vfs::Vfs};
use jni_sys::{JNIEnv, jclass, jint, jlongArray, jobjectArray, jstring};
use polymer_hook::android::ImportTable;
use std::ffi::CStr;

struct Env(*mut JNIEnv);

impl Env {
    fn string(&self, value: jstring) -> String {
        let functions = unsafe { &**self.0 };
        let chars = unsafe { (functions.GetStringUTFChars.unwrap())(self.0, value, std::ptr::null_mut()) };
        let text = unsafe { CStr::from_ptr(chars) }.to_string_lossy().into_owned();
        unsafe { (functions.ReleaseStringUTFChars.unwrap())(self.0, value, chars) };
        text
    }

    fn strings(&self, array: jobjectArray) -> Vec<String> {
        let functions = unsafe { &**self.0 };
        let length = unsafe { (functions.GetArrayLength.unwrap())(self.0, array) };
        (0..length)
            .map(|index| self.string(unsafe { (functions.GetObjectArrayElement.unwrap())(self.0, array, index) }))
            .collect()
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_guest_GuestSurface_substitute(
    env: *mut JNIEnv,
    class: jclass,
    libraries: jstring,
    session: jstring,
    graphics: jint,
) {
    let env = Env(env);
    let functions = unsafe { &**env.0 };
    let class = unsafe { (functions.NewGlobalRef.unwrap())(env.0, class) };
    let screen = unsafe { (functions.GetStaticMethodID.unwrap())(env.0, class, c"screen".as_ptr(), c"(Landroid/view/Surface;)I".as_ptr()) };
    let window = unsafe { (functions.GetStaticMethodID.unwrap())(env.0, class, c"window".as_ptr(), c"(I)Landroid/view/Surface;".as_ptr()) };
    ImportTable::target(&env.string(libraries));
    Surface::substitute(class, screen, window, env.string(session), graphics);
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_guest_GuestFilesystem_configure(
    env: *mut JNIEnv,
    _class: jclass,
    from: jobjectArray,
    to: jobjectArray,
    excluded: jobjectArray,
    endpoint: jstring,
    socket: jstring,
    libraries: jobjectArray,
) {
    let env = Env(env);
    let identities = env.strings(from).into_iter().zip(env.strings(to)).collect();
    for library in env.strings(libraries) {
        ImportTable::target(&library);
    }
    Vfs::configure(identities, env.strings(excluded), env.string(endpoint), env.string(socket));
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_guest_GuestFilesystem_counters(env: *mut JNIEnv, _class: jclass) -> jlongArray {
    let functions = unsafe { &**env };
    let counters = Vfs::counters();
    let array = unsafe { (functions.NewLongArray.unwrap())(env, counters.len() as i32) };
    unsafe { (functions.SetLongArrayRegion.unwrap())(env, array, 0, counters.len() as i32, counters.as_ptr()) };
    array
}

/// Starts the plugin's hook scripts, with `loader` as the class loader their `Hook.java` calls use.
#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_guest_GuestScripts_start(
    mut env: ::jni::JNIEnv,
    _class: jclass,
    session: ::jni::objects::JString,
    directory: ::jni::objects::JString,
    loader: ::jni::objects::JObject,
) {
    let (Ok(session), Ok(directory), Ok(loader), Ok(vm)) =
        (env.get_string(&session), env.get_string(&directory), env.new_global_ref(loader), env.get_java_vm())
    else {
        return;
    };
    polymer_hook_script::Scripts::start_android(vm, loader, &String::from(session), std::path::Path::new(&String::from(directory)));
}
