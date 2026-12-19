#[cfg(any(target_os = "macos", all(target_os = "linux", target_arch = "aarch64")))]
mod aarch64;
#[cfg(unix)]
mod itanium;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(all(target_os = "linux", not(target_arch = "aarch64")))]
mod x86_64;

#[cfg(any(target_os = "macos", all(target_os = "linux", target_arch = "aarch64")))]
pub(crate) use aarch64::Detour;
#[cfg(target_os = "linux")]
use linux::Pages;
#[cfg(target_os = "linux")]
pub(crate) use linux::Platform;
#[cfg(target_os = "macos")]
use macos::Pages;
#[cfg(target_os = "macos")]
pub(crate) use macos::Platform;
#[cfg(windows)]
pub(crate) use windows::{Detour, Platform};
#[cfg(all(target_os = "linux", not(target_arch = "aarch64")))]
pub(crate) use x86_64::Detour;
