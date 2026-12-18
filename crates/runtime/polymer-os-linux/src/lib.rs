//! Linux operating-system services for Polymer.
#![cfg(target_os = "linux")]

mod output_watcher;
mod performance;

pub use output_watcher::DefaultOutputWatcher;
pub use performance::PerformanceCounter;
