#![forbid(unsafe_code)]

mod capture;
mod config;
mod manager;
mod screenshot;
mod surface;

pub use capture::{CaptureCallbacks, ConsumerPreference, FrameRouter, bind};
pub use config::{TrackedSurfaceConfig, TrackedSurfaceId};
pub use manager::SurfaceManager;
pub use polymer_protocol::{GraphicsHook, GuestInput, GuestWindowId, HotkeyChord};
pub use screenshot::RgbaScreenshot;
pub use surface::{
    SurfaceError, SurfaceEvent, SurfaceEventReceiver, SurfaceEventSender, SurfaceFrameReceiver,
    SurfaceFrameUpdate, SurfaceInputSink, SurfaceOffer, SurfacePointerUpdate, SurfaceSource,
    TrackedSurfaceHandle,
};
