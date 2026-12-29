use crate::{LocalSocket, Message, shared};
use std::{
    io,
    sync::{Arc, Weak},
};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::InputWake;
#[cfg(windows)]
pub(super) use windows::Waiter;

#[cfg(any(target_os = "linux", target_os = "android"))]
mod linux;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub use linux::InputWake;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(super) use linux::Waiter;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::InputWake;
#[cfg(target_os = "macos")]
pub(super) use macos::{Subscribers, Waiter};

#[cfg(not(target_os = "macos"))]
#[derive(Default)]
pub(super) struct Subscribers(Vec<Weak<InputWake>>);

#[cfg(not(target_os = "macos"))]
impl Subscribers {
    pub fn subscribe(&mut self, _: &shared::Publisher) -> io::Result<Arc<InputWake>> {
        let wake = Arc::new(InputWake::new()?);
        self.0.retain(|w| w.strong_count() != 0);
        self.0.push(Arc::downgrade(&wake));
        Ok(wake)
    }

    pub fn notify(&mut self) -> io::Result<()> {
        let mut result = Ok(());
        self.0.retain(|entry| {
            let Some(wake) = entry.upgrade() else {
                return false;
            };
            if let Err(error) = wake.notify() {
                result = Err(error);
            }
            true
        });
        result
    }
}
