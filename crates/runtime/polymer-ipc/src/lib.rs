//! Polymer IPC transports.

pub mod control;
pub mod input;

pub mod shared;

#[cfg(any(target_os = "linux", target_os = "android"))]
pub use control::FdResources;
#[cfg(windows)]
pub use control::Win32Resources;
pub use control::{
    BlobKind, ChannelFrame, LocalSocket, LocalSocketListener, Message, StreamReady, WireFeedback,
};

#[cfg(target_os = "macos")]
pub mod xpc;
