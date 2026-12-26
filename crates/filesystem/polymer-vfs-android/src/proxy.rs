use dashmap::DashMap;
use jni::{
    JNIEnv,
    objects::{JByteArray, JClass, JValue},
    sys::{jint, jlong},
};
use polymer_jni::JavaClass;
use polymer_vfs::OpenFile;
use polymer_vfs_server::{FileProxy, Session};
use std::{
    cell::RefCell,
    io,
    os::fd::{FromRawFd, OwnedFd},
    sync::{
        Arc, LazyLock,
        atomic::{AtomicI64, Ordering},
    },
};
use zerocopy::FromBytes;

static PROXY_FILE: JavaClass = JavaClass::new("gg.polymer.frontend.vfs.ProxyFile");
static FILES: LazyLock<DashMap<jlong, Arc<dyn OpenFile>>> = LazyLock::new(DashMap::new);
static NEXT: AtomicI64 = AtomicI64::new(1);

thread_local! {
    /// The bytes of a callback's read or write, kept between the calls a callback thread makes.
    static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Serves virtual files through `StorageManager.openProxyFileDescriptor`, whose
/// callbacks in `gg.polymer.frontend.vfs.ProxyFile` call back into the open file.
pub(crate) struct ProxyFiles;

impl ProxyFiles {
    /// The file `handle` names, while `ProxyFile` has not released it.
    fn file(handle: jlong) -> Result<Arc<dyn OpenFile>, jint> {
        FILES
            .get(&handle)
            .map(|file| Arc::clone(&file))
            .ok_or(-libc::EBADF)
    }

    /// The file `handle` names, with a callback's `offset` and `size`, which must not be negative.
    fn at(
        handle: jlong,
        offset: jlong,
        size: jint,
    ) -> Result<(Arc<dyn OpenFile>, u64, usize), jint> {
        let offset = u64::try_from(offset).map_err(|_| -libc::EINVAL)?;
        let size = usize::try_from(size).map_err(|_| -libc::EINVAL)?;
        Ok((Self::file(handle)?, offset, size))
    }

    fn errno(error: polymer_vfs::VfsError) -> jint {
        -Session::errno(error)
    }
}

impl FileProxy for ProxyFiles {
    fn open(&self, file: Arc<dyn OpenFile>, write: bool) -> io::Result<OwnedFd> {
        let handle = NEXT.fetch_add(1, Ordering::Relaxed);
        FILES.insert(handle, file);
        let opened = PROXY_FILE.with(|env, context, class| {
            env.call_static_method(
                class,
                "open",
                "(Landroid/content/Context;JZ)I",
                &[
                    JValue::Object(context),
                    JValue::Long(handle),
                    JValue::Bool(write.into()),
                ],
            )?
            .i()
        });
        match opened {
            // SAFETY: `ProxyFile.open` detached the descriptor for this process to own.
            Ok(descriptor) => Ok(unsafe { OwnedFd::from_raw_fd(descriptor) }),
            Err(error) => {
                FILES.remove(&handle);
                Err(error)
            }
        }
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_vfs_ProxyFile_size(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jlong {
    match ProxyFiles::file(handle).map(|file| file.metadata()) {
        Ok(Ok(metadata)) => metadata.len as jlong,
        Ok(Err(error)) => ProxyFiles::errno(error).into(),
        Err(errno) => errno.into(),
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_vfs_ProxyFile_read(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    offset: jlong,
    size: jint,
    data: JByteArray,
) -> jint {
    let (file, offset, size) = match ProxyFiles::at(handle, offset, size) {
        Ok(found) => found,
        Err(errno) => return errno,
    };
    BUFFER.with_borrow_mut(|buffer| {
        buffer.resize(size, 0);
        let mut filled = 0;
        while filled < size {
            match file.read(offset + filled as u64, &mut buffer[filled..size]) {
                Ok(0) => break,
                Ok(count) => filled += count,
                Err(error) => return ProxyFiles::errno(error),
            }
        }
        let bytes = <[i8]>::ref_from_bytes(&buffer[..filled]).expect("i8 takes any byte");
        match env.set_byte_array_region(&data, 0, bytes) {
            Ok(()) => filled as jint,
            Err(_) => -libc::EIO,
        }
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_vfs_ProxyFile_write(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    offset: jlong,
    size: jint,
    data: JByteArray,
) -> jint {
    let (file, offset, size) = match ProxyFiles::at(handle, offset, size) {
        Ok(found) => found,
        Err(errno) => return errno,
    };
    BUFFER.with_borrow_mut(|buffer| {
        buffer.resize(size, 0);
        let bytes = &mut buffer[..size];
        if env
            .get_byte_array_region(
                &data,
                0,
                <[i8]>::mut_from_bytes(bytes).expect("i8 takes any byte"),
            )
            .is_err()
        {
            return -libc::EIO;
        }
        let mut written = 0;
        while written < size {
            match file.write(offset + written as u64, &bytes[written..]) {
                Ok(0) => return -libc::EIO,
                Ok(count) => written += count,
                Err(error) => return ProxyFiles::errno(error),
            }
        }
        written as jint
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_vfs_ProxyFile_fsync(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    match ProxyFiles::file(handle) {
        Ok(file) => file.sync().map_or_else(ProxyFiles::errno, |()| 0),
        Err(errno) => errno,
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_vfs_ProxyFile_release(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let Some((_, file)) = FILES.remove(&handle) else {
        return;
    };
    if let Err(error) = file.flush() {
        tracing::warn!(%error, "polymer: a proxied guest file failed to flush");
    }
}
