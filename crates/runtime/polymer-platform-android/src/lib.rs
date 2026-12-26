//! Android guest sessions: an emulator hosted in one of Polymer's guest
//! process slots, started through its activity and watched through a pidfd.
#![cfg(target_os = "android")]

mod guest;
mod installed;
mod java;
mod process;

pub use guest::GuestPlatform;
pub use installed::InstalledPackage;
