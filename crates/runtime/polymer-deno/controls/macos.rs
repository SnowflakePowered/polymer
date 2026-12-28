use super::{Controls, Unsubscribe};
use polymer_os_macos::DefaultOutputWatcher;
use polymer_platform::NormalizedVolume;
use polymer_platform_macos::SystemAudioState;
use std::{ffi::c_void, io, ptr};

const DISPLAY_SERVICES: &str =
    "/System/Library/PrivateFrameworks/DisplayServices.framework/DisplayServices";
type DisplayCallback = unsafe extern "C" fn(u32, u32, *mut c_void);
type BrightnessCallback =
    unsafe extern "C" fn(*const c_void, *mut c_void, *const c_void, *const c_void, *const c_void);

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGMainDisplayID() -> u32;
    fn CGDisplayRegisterReconfigurationCallback(
        callback: DisplayCallback,
        data: *mut c_void,
    ) -> i32;
    fn CGDisplayRemoveReconfigurationCallback(callback: DisplayCallback, data: *mut c_void) -> i32;
}

impl Controls {
    pub(super) fn listen(volume: bool) -> Option<Unsubscribe> {
        if !volume {
            return Self::watch_display();
        }
        let output = DefaultOutputWatcher::new(|| Self::changed(true, true)).ok()?;
        let channels = SystemAudioState::watch_volume(|| Self::changed(true, false)).ok()?;
        Some(Box::new(move || drop((channels, output))))
    }

    fn watch_display() -> Option<Unsubscribe> {
        type Register = unsafe extern "C" fn(u32, u32, BrightnessCallback) -> i32;
        type Unregister = unsafe extern "C" fn(u32, u32) -> i32;
        unsafe extern "C" fn changed(
            _: *const c_void,
            _: *mut c_void,
            _: *const c_void,
            _: *const c_void,
            _: *const c_void,
        ) {
            Controls::changed(false, false);
        }
        unsafe extern "C" fn reconfigured(_: u32, flags: u32, _: *mut c_void) {
            if flags & 1 == 0 {
                Controls::changed(false, true);
            }
        }
        unsafe {
            let library = libloading::Library::new(DISPLAY_SERVICES).ok()?;
            let register = library
                .get::<Register>(b"DisplayServicesRegisterForBrightnessChangeNotifications")
                .ok()?;
            let unregister = *library
                .get::<Unregister>(b"DisplayServicesUnregisterForBrightnessChangeNotifications")
                .ok()?;
            let display = CGMainDisplayID();
            if register(display, display, changed) != 0 {
                return None;
            }
            CGDisplayRegisterReconfigurationCallback(reconfigured, ptr::null_mut());
            Some(Box::new(move || {
                CGDisplayRemoveReconfigurationCallback(reconfigured, ptr::null_mut());
                unregister(display, display);
                drop(library);
            }))
        }
    }

    pub(super) fn volume(value: Option<f32>) -> io::Result<f32> {
        if let Some(volume) = value.and_then(NormalizedVolume::new) {
            SystemAudioState::set_volume(volume)?;
        }
        let state = SystemAudioState::read()?;
        if !state.available {
            return Err(io::Error::other("No default output device"));
        }
        Ok(state.volume.get())
    }

    pub(super) fn brightness(value: Option<f32>) -> io::Result<f32> {
        type Get = unsafe extern "C" fn(u32, *mut f32) -> i32;
        type Set = unsafe extern "C" fn(u32, f32) -> i32;
        unsafe {
            let library = libloading::Library::new(DISPLAY_SERVICES).map_err(io::Error::other)?;
            let display = CGMainDisplayID();
            if let Some(level) = value {
                let set = library
                    .get::<Set>(b"DisplayServicesSetBrightness")
                    .map_err(io::Error::other)?;
                if set(display, level) != 0 {
                    return Err(io::Error::other("Cannot set display brightness"));
                }
            }
            let get = library
                .get::<Get>(b"DisplayServicesGetBrightness")
                .map_err(io::Error::other)?;
            let mut level = 0.;
            if get(display, &mut level) != 0 {
                return Err(io::Error::other("Cannot read display brightness"));
            }
            Ok(level)
        }
    }
}
