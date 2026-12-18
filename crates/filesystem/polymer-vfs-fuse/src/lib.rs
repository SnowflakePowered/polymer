//! FUSE adapter for Polymer's platform-neutral virtual filesystem.

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
pub use linux::FuseFilesystemHost;
