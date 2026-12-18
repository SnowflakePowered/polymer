#![cfg(windows)]
mod desktop;
mod detour;
mod fixed_window;
#[cfg(feature = "graphics")]
mod graphics;
mod handles;
mod isolation;
mod output_watcher;
mod system_status;
mod timing;
mod types;
mod window;
mod window_lifetime;

pub use desktop::PrivateDesktop;
pub use detour::{InlineDetour, call_original};
pub use fixed_window::FixedWindowBinding;
#[cfg(feature = "graphics")]
pub use graphics::GraphicsSupport;
pub use handles::duplicate_handle_into_process;
pub use isolation::KillOnCloseJob;
pub use output_watcher::DefaultOutputWatcher;
pub use system_status::SystemStatus;
pub use timing::{performance_counter, performance_frequency};
pub use types::{NativeWindow, ProcessId};
pub use window::{ExtendedTitleBar, WindowKeyForwarder};
pub use window_lifetime::WindowLifetime;
