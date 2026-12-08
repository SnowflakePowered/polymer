#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
pub(crate) use macos::{Detour, Platform};
#[cfg(windows)]
pub(crate) use windows::{Detour, Platform};
