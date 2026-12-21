//! The guest filesystem server shared by the FSKit and Android hosts: a
//! path-based request protocol over a [`polymer_vfs::PreparedFilesystem`].
#![cfg(unix)]

#[cfg(target_os = "android")]
mod android;
#[cfg(feature = "server")]
mod session;
pub mod wire;

#[cfg(target_os = "android")]
pub use android::UnixClient;
#[cfg(all(target_os = "android", feature = "server"))]
pub use android::{FileProxy, UnixServer};
#[cfg(feature = "server")]
pub use session::Session;
