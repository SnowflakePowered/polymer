//! Shared producer connection and publication. Native resource creation stays
//! in each graphics backend.
#[cfg(windows)]
pub mod d3d12;
mod descriptor;
#[cfg(windows)]
mod export;
mod failure;

mod retry;

mod session;
#[cfg(any(windows, target_os = "linux"))]
mod window;
pub use descriptor::ExportDescriptor;
pub use failure::SessionFailure;
pub use retry::ConnectionRetry;
pub use session::ProducerSession;
#[cfg(any(windows, target_os = "linux"))]
pub use window::ProducerWindows;
