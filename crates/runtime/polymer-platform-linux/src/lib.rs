//! Linux guest sessions: a supervised process tree, an optional private X
//! display driven with XTest, and per-guest PipeWire stream volume.
#![cfg(target_os = "linux")]

mod audio;
mod display;
mod guest;
mod process;

pub use guest::GuestPlatform;
