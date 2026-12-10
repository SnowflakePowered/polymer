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
#[cfg(windows)]
mod window;
pub use descriptor::ExportDescriptor;
pub use failure::SessionFailure;
pub use retry::ConnectionRetry;
pub use session::ProducerSession;
#[cfg(windows)]
pub use window::ProducerWindows;
