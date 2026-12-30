use crate::polymer::{PolymerNotification, PolymerNotificationSender};
use deno_core::{OpState, op2};
use deno_error::JsErrorBox;
use std::{io, sync::Mutex};
use tokio::sync::mpsc::WeakUnboundedSender;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

static CLIENTS: Mutex<Vec<WeakUnboundedSender<PolymerNotification>>> = Mutex::new(Vec::new());

type Unsubscribe = Box<dyn FnOnce()>;

#[derive(Default)]
pub(crate) struct Controls {
    subscriptions: [Option<Unsubscribe>; 3],
}

impl Drop for Controls {
    fn drop(&mut self) {
        for stop in self.subscriptions.iter_mut().filter_map(Option::take) {
            stop();
        }
    }
}

impl Controls {
    pub(crate) fn subscribe(sender: &PolymerNotificationSender) {
        let mut clients = CLIENTS.lock().unwrap();
        clients.retain(|client| client.strong_count() > 0);
        clients.push(sender.downgrade());
    }

    fn notify(event: PolymerNotification) {
        CLIENTS.lock().unwrap().retain(|client| {
            client
                .upgrade()
                .is_some_and(|sender| sender.send(event.clone()).is_ok())
        });
    }

    fn changed(volume: bool, rebind: bool) {
        Self::notify(PolymerNotification::SystemLevelChanged { volume, rebind });
    }

    pub(crate) fn status_changed(network: bool) {
        if network {
            crate::sys::NETWORK_CHANGED.notify_waiters();
        }
        Self::notify(PolymerNotification::SystemStatusChanged { network });
    }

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

#[op2(fast)]
pub(super) fn op_system_status_watch(state: &mut OpState, network: bool, enabled: bool) {
    #[cfg(windows)]
    if network && enabled {
        polymer_os_windows::SystemStatus::on_network_change(|| Controls::status_changed(true));
    }
    if network {
        return;
    }
    let battery = &mut state.borrow_mut::<Controls>().subscriptions[2];
    if let Some(stop) = battery.take() {
        stop();
    }
    #[cfg(any(windows, target_os = "linux"))]
    if enabled {
        *battery = Controls::watch_battery();
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = enabled;
}

#[op2(fast)]
pub(super) fn op_system_watch(state: &mut OpState, volume: bool, enabled: bool) -> bool {
    let subscription = &mut state.borrow_mut::<Controls>().subscriptions[volume as usize];
    if let Some(stop) = subscription.take() {
        stop();
    }
    if !enabled {
        return false;
    }
    *subscription = Controls::listen(volume);
    #[cfg(windows)]
    if !volume && !Controls::internal_displays_only() {
        return false;
    }
    subscription.is_some() && !(cfg!(target_os = "android") && volume)
}

#[op2]
pub(super) async fn op_system_read(volume: bool) -> Option<f32> {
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
