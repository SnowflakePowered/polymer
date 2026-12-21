use jni::{
    JNIEnv, JavaVM,
    objects::{JByteArray, JClass, JObject, JValue},
    sys::{jint, jlong},
};
use polymer_vfs::OpenFile;
use polymer_vfs_server::{FileProxy, Session};
use std::{
    io,
    os::fd::{FromRawFd, OwnedFd},
    sync::Arc,
};

/// Serves virtual files through `StorageManager.openProxyFileDescriptor`, whose
/// callbacks in `gg.polymer.vfs.ProxyFile` call back into the open file.
pub(crate) struct ProxyFiles;

type Handle = Arc<dyn OpenFile>;

impl ProxyFiles {
    fn file<'a>(handle: jlong) -> &'a Handle {
        unsafe { &*(handle as *const Handle) }
    }

    fn errno(error: polymer_vfs::VfsError) -> jint {
        -Session::errno(error)
    }

    fn java(error: jni::errors::Error) -> io::Error {
        io::Error::other(error.to_string())
    }
}

impl FileProxy for ProxyFiles {
    fn open(&self, file: Arc<dyn OpenFile>, write: bool) -> io::Result<OwnedFd> {
        let context = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(context.vm().cast()) }.map_err(Self::java)?;
        let mut env = vm.attach_current_thread().map_err(Self::java)?;
        let application = unsafe { JObject::from_raw(context.context().cast()) };
        let handle = Box::into_raw(Box::new(file)) as jlong;
        let opened = env
            .call_method(&application, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
            .and_then(|loader| {
                let name = env.new_string("gg.polymer.vfs.ProxyFile")?;
                env.call_method(
                    loader.l()?,
                    "loadClass",
                    "(Ljava/lang/String;)Ljava/lang/Class;",
                    &[JValue::Object(&name)],
                )
            })
            .and_then(|class| {
                let class = JClass::from(class.l()?);
                env.call_static_method(
                    class,
                    "open",
                    "(Landroid/content/Context;JZ)I",
                    &[JValue::Object(&application), JValue::Long(handle), JValue::Bool(write.into())],
                )
            })
            .and_then(|descriptor| descriptor.i());
        match opened {
            Ok(descriptor) => Ok(unsafe { OwnedFd::from_raw_fd(descriptor) }),
            Err(error) => {
                if env.exception_check().unwrap_or(false) {
                    let _ = env.exception_describe();
                    let _ = env.exception_clear();
                }
                drop(unsafe { Box::from_raw(handle as *mut Handle) });
                Err(Self::java(error))
            }
        }
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_vfs_ProxyFile_size(_env: JNIEnv, _class: JClass, handle: jlong) -> jlong {
    match ProxyFiles::file(handle).metadata() {
        Ok(metadata) => metadata.len as jlong,
        Err(error) => ProxyFiles::errno(error).into(),
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_vfs_ProxyFile_read(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    offset: jlong,
    size: jint,
    data: JByteArray,
) -> jint {
    let file = ProxyFiles::file(handle);
    let mut buffer = vec![0u8; size.max(0) as usize];
    let mut filled = 0;
    while filled < buffer.len() {
        match file.read(offset as u64 + filled as u64, &mut buffer[filled..]) {
            Ok(0) => break,
            Ok(count) => filled += count,
            Err(error) => return ProxyFiles::errno(error),
        }
    }
    let bytes = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<i8>(), filled) };
    match env.set_byte_array_region(&data, 0, bytes) {
        Ok(()) => filled as jint,
        Err(_) => -libc::EIO,
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_vfs_ProxyFile_write(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    offset: jlong,
    size: jint,
    data: JByteArray,
) -> jint {
    let mut buffer = vec![0i8; size.max(0) as usize];
    if env.get_byte_array_region(&data, 0, &mut buffer).is_err() {
        return -libc::EIO;
    }
    let bytes = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), buffer.len()) };
    let file = ProxyFiles::file(handle);
    let mut written = 0;
    while written < bytes.len() {
        match file.write(offset as u64 + written as u64, &bytes[written..]) {
            Ok(0) => return -libc::EIO,
            Ok(count) => written += count,
            Err(error) => return ProxyFiles::errno(error),
        }
    }
    written as jint
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_vfs_ProxyFile_fsync(_env: JNIEnv, _class: JClass, handle: jlong) -> jint {
    ProxyFiles::file(handle).sync().map_or_else(ProxyFiles::errno, |()| 0)
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_vfs_ProxyFile_release(_env: JNIEnv, _class: JClass, handle: jlong) {
    let file = unsafe { Box::from_raw(handle as *mut Handle) };
    if let Err(error) = file.flush() {
        tracing::warn!(%error, "polymer: a proxied guest file failed to flush");
    }
}
