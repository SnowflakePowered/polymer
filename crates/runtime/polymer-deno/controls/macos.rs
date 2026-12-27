use super::Controls;
use polymer_platform::NormalizedVolume;
use polymer_platform_macos::SystemAudioState;
use std::io;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGMainDisplayID() -> u32;
}

impl Controls {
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
            let library = libloading::Library::new(
                "/System/Library/PrivateFrameworks/DisplayServices.framework/DisplayServices",
            )
            .map_err(io::Error::other)?;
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
