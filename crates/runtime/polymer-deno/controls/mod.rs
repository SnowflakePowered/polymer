use deno_core::op2;
use deno_error::JsErrorBox;
use std::io;

#[cfg(target_os = "android")]
pub(super) mod android;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

struct Controls;

impl Controls {
    #[cfg(any(windows, target_os = "linux"))]
    fn brightness(value: Option<f32>) -> io::Result<f32> {
        use brightness::blocking::{Brightness, brightness_devices};
        let (device, current) = brightness_devices()
            .flatten()
            .find_map(|device| device.get().ok().map(|level| (device, level)))
            .ok_or_else(|| io::Error::other("No controllable backlight"))?;
        let Some(level) = value else {
            return Ok(current as f32 / 100.);
        };
        device
            .set((level * 100.).round() as u32)
            .map_err(io::Error::other)?;
        device
            .get()
            .map(|v| v as f32 / 100.)
            .map_err(io::Error::other)
    }

    fn level(volume: bool, value: Option<f32>) -> io::Result<f32> {
        #[cfg(target_os = "android")]
        return android::Home::level(volume, value);
        #[cfg(not(target_os = "android"))]
        if volume {
            Self::volume(value)
        } else {
            Self::brightness(value)
        }
    }

    fn home(method: String, args: String) -> Result<String, JsErrorBox> {
        #[cfg(target_os = "android")]
        return android::Home::call(&method, &args).map_err(JsErrorBox::from_err);
        #[cfg(not(target_os = "android"))]
        {
            let _ = (method, args);
            Err(JsErrorBox::generic("Android only"))
        }
    }
}

#[op2]
pub(super) fn op_system_level(volume: bool, value: Option<f32>) -> Result<Option<f32>, JsErrorBox> {
    if value.is_some_and(|v| !(0.0..=1.0).contains(&v)) {
        return Err(JsErrorBox::range_error("Expected a level between 0 and 1"));
    }
    match Controls::level(volume, value) {
        Ok(level) => Ok(Some(level)),
        Err(_) if value.is_none() => Ok(None),
        Err(error) => Err(JsErrorBox::from_err(error)),
    }
}

#[op2]
pub(super) async fn op_system_poll(volume: bool) -> Option<f32> {
    tokio::time::sleep(std::time::Duration::from_millis(750)).await;
    tokio::task::spawn_blocking(move || Controls::level(volume, None).ok())
        .await
        .ok()
        .flatten()
}

#[op2]
#[string]
pub(super) fn op_android_snapshot(#[string] method: String) -> Result<String, JsErrorBox> {
    Controls::home(method, "{}".into())
}

#[op2]
#[string]
pub(super) async fn op_android_call(
    #[string] method: String,
    #[string] args: String,
) -> Result<String, JsErrorBox> {
    tokio::task::spawn_blocking(move || Controls::home(method, args))
        .await
        .map_err(JsErrorBox::from_err)?
}
