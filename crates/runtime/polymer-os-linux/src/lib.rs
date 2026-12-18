//! Linux operating-system services for Polymer.
#![cfg(target_os = "linux")]

mod output_watcher;
mod performance;
mod window;

pub use output_watcher::DefaultOutputWatcher;
pub use performance::PerformanceCounter;
pub use window::{NativeWindow, WindowLifetime};
