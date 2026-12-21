//! `libpolymer_guest.so`: the hooks Polymer installs in a hosted emulator's process.
#![cfg(target_os = "android")]
#![recursion_limit = "512"]

mod input;
mod jni;
mod surface;
mod vfs;

use std::ffi::CString;

pub(crate) struct Logcat;

impl Logcat {
    pub(crate) fn info(message: &str) {
        let Ok(text) = CString::new(message) else {
            return;
        };
        unsafe {
            ndk_sys::__android_log_write(
                ndk_sys::android_LogPriority::ANDROID_LOG_INFO.0 as i32,
                c"polymer".as_ptr(),
                text.as_ptr(),
            )
        };
    }
}
