#[cfg(any(
    target_os = "macos",
    all(
        any(target_os = "linux", target_os = "android"),
        target_arch = "aarch64"
    )
))]
mod aarch64;
#[cfg(any(unix, windows))]
mod itanium;
#[cfg(any(target_os = "linux", target_os = "android"))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(all(
    any(target_os = "linux", target_os = "android"),
    not(target_arch = "aarch64")
))]
mod x86_64;

#[cfg(any(
    target_os = "macos",
    all(
        any(target_os = "linux", target_os = "android"),
        target_arch = "aarch64"
    )
))]
pub(crate) use aarch64::Detour;
#[cfg(any(target_os = "linux", target_os = "android"))]
use linux::Pages;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) use linux::Platform;
#[cfg(target_os = "macos")]
use macos::Pages;
#[cfg(target_os = "macos")]
pub(crate) use macos::Platform;
#[cfg(windows)]
pub(crate) use windows::{Detour, Platform};
#[cfg(all(
    any(target_os = "linux", target_os = "android"),
    not(target_arch = "aarch64")
))]
pub(crate) use x86_64::Detour;
