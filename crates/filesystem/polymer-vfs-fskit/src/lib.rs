//! FSKit host for the mandatory guest virtual filesystem.
#![cfg(target_os = "macos")]
mod host;
mod server;
pub use host::FsKitFilesystemHost;
use polymer_vfs_server::wire;
mod extension;
