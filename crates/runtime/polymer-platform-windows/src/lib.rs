#![cfg(windows)]
mod guest;
mod process;

pub use guest::GuestPlatform;
pub use polymer_os_windows::{
    KillOnCloseJob, NativeWindow, PrivateDesktop, ProcessId, duplicate_handle_into_process,
};
pub use process::{
    ProcessArchitecture, executable_architecture, process_architecture, process_tree_ids,
    resume_initial_thread,
};
