//! Shared contracts for a native guest session. Native OS objects stay in backends.

#![forbid(unsafe_code)]

mod audio;
mod types;
mod vulkan_layer;

pub use audio::{AudioState, NormalizedVolume};
pub use polymer_protocol::{AndroidIntent, GraphicsHook, Hooks, InputHook, IntentExtra};
use std::{ffi::OsString, io, path::PathBuf};
pub use types::{
    GuestInput, GuestWindowId, HotkeyChord, ProcessArchitecture, ProcessExit, ProcessExitReceiver,
    ProcessId,
};
pub use vulkan_layer::VulkanLayer;

/// Platform launch mechanics consume a command inside the mandatory VFS mount.
pub struct GuestLaunchRequest {
    pub session: String,
    pub executable: polymer_vfs::VfsPathBuf,
    pub arguments: Vec<String>,
    pub environment: Vec<(OsString, OsString)>,
    pub working_directory: Option<PathBuf>,
    pub artifact_root: PathBuf,
    pub hooks: Hooks,
    /// Desktop isolation only; filesystem virtualization is always required.
    pub isolate: bool,
    pub render_configuration: polymer_protocol::RenderConfiguration,
    /// The activity an Android guest starts with; desktop guests ignore it.
    pub intent: Option<AndroidIntent>,
    /// Android only; whether the guest answers requests for the host's signing certificates with the emulator's.
    pub adopt_package_id: bool,
    /// Android only; whether the guest keeps the emulator's Google Play licence check from running.
    pub bypass_license_check: bool,
}

impl GuestLaunchRequest {
    pub fn resolve_executable(
        &self,
        filesystem: &polymer_vfs::MountedFilesystem,
    ) -> io::Result<String> {
        let binding = filesystem
            .filesystem()
            .compiled()
            .resolve(&self.executable)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "guest executable is not mounted")
            })?;
        if !binding.permissions().can_execute() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "guest executable mount is not executable",
            ));
        }
        Ok(filesystem.endpoint().project(self.executable.as_path()))
    }

    pub fn write_hook_scripts(&self) -> io::Result<Option<tempfile::TempDir>> {
        if self.hooks.scripts.is_empty() {
            return Ok(None);
        }
        let directory = tempfile::Builder::new()
            .prefix("polymer-hook-scripts-")
            .tempdir()?;
        for (index, script) in self.hooks.scripts.iter().enumerate() {
            std::fs::write(directory.path().join(format!("{index:02}.js")), script)?;
        }
        Ok(Some(directory))
    }
}

/// Owns process supervision, desktop isolation, window input, and process audio.
/// Thread-affine resources are dispatched to backend-owned threads internally.
pub trait Guest: Send {
    fn id(&self) -> ProcessId;
    fn architecture(&self) -> ProcessArchitecture;
    fn subscribe_exit(&self) -> io::Result<ProcessExitReceiver>;
    fn send_input(&self, input: GuestInput) -> io::Result<()>;
    fn audio_state(&self) -> io::Result<AudioState>;
    fn set_volume(&self, volume: NormalizedVolume) -> io::Result<()>;
    fn set_muted(&self, muted: bool) -> io::Result<()>;
    /// Stops the guest tree before releasing its desktop and audio resources.
    /// Repeated calls are harmless; Drop must also attempt cleanup.
    fn terminate_tree_and_wait(&mut self) -> io::Result<()>;
}
