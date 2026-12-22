//! Consumes guest frames on Android: the guest renders into the window of an
//! `AImageReader` owned here, and surface-control layers present its buffers.
#![cfg(target_os = "android")]
mod java;
mod layer;
mod stream;

pub use layer::{Layer, LayerBuffer, Placement};
pub use stream::{Frame, ImageStream};
