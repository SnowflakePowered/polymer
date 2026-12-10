//! Windows-specific handle, process, desktop, timing, and window utilities.

mod desktop;
mod detour;
mod handles;
mod isolation;
mod process;
mod timing;
mod types;
mod window;

pub use desktop::PrivateDesktop;
pub use detour::{InlineDetour, call_original};
pub use handles::duplicate_handle_into_process;
pub use isolation::KillOnCloseJob;
pub use process::{
    ProcessArchitecture, executable_architecture, process_architecture, process_tree_ids,
    resume_initial_thread,
};
pub use timing::{performance_counter, performance_frequency};
pub use types::{NativeWindow, ProcessId};
pub use window::{ExtendedTitleBar, WindowKeyForwarder};

mod fixed_window;
pub use fixed_window::FixedWindowBinding;
mod window_lifetime;
pub use window_lifetime::WindowLifetime;

mod guest;
pub use guest::GuestPlatform;

mod graphics;
pub use graphics::GraphicsSupport;

mod system_status;
pub use system_status::SystemStatus;

mod output_watcher;
pub use output_watcher::DefaultOutputWatcher;
