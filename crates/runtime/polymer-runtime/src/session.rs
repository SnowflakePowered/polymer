//! Application-level ownership of one emulator process session.

use crate::{AudioState, EmulatorInstance, EmulatorLaunchConfig, InstanceState, NormalizedVolume};

pub fn filesystem_host() -> impl polymer_vfs::FilesystemHost {
    #[cfg(windows)]
    let host = polymer_vfs_winfsp::WinFspFilesystemHost::default();
    #[cfg(target_os = "macos")]
    let host = polymer_vfs_fskit::FsKitFilesystemHost::new("gg.polymer.filesystem");
    #[cfg(target_os = "linux")]
    let host = polymer_vfs_fuse::FuseFilesystemHost;
    #[cfg(target_os = "android")]
    let host = polymer_vfs_android::AndroidFilesystemHost;
    #[cfg(not(any(
        windows,
        target_os = "macos",
        target_os = "linux",
        target_os = "android"
    )))]
    let host = polymer_vfs::UnsupportedFilesystemHost;
    host
}

/// Validates and mounts a plugin-prepared filesystem for an emulator launch.
pub fn mount_prepared_filesystem(
    host: &dyn polymer_vfs::FilesystemHost,
    prepared: polymer_vfs::PreparedFilesystemLaunch,
    command: &str,
) -> Result<polymer_vfs::MountedFilesystem, String> {
    prepared
        .validate_command(command)
        .map_err(|error| error.to_string())?;
    if !host.supported() {
        return Err(
            "the plugin prepared a virtual filesystem, but no filesystem host is available"
                .to_owned(),
        );
    }
    host.mount(prepared.endpoint().clone(), prepared.filesystem().clone())
        .map_err(|error| error.to_string())
}

/// The work of starting an emulator that blocks: mounting its filesystem, spawning the guest
/// and loading its hooks. It runs on any thread.
pub struct SessionStart {
    pub config: EmulatorLaunchConfig,
    pub filesystem: polymer_vfs::PreparedFilesystemLaunch,
    pub wake: Box<dyn Fn() + Send + Sync>,
}

impl SessionStart {
    pub fn run(self) -> Result<StartedSession, String> {
        let filesystem =
            mount_prepared_filesystem(&filesystem_host(), self.filesystem, &self.config.command)?;
        let wake = self.wake;
        match EmulatorInstance::launch_with_input(self.config, &filesystem, wake, |_| Ok(())) {
            Ok(instance) => Ok(StartedSession {
                instance,
                filesystem,
            }),
            Err(error) => Err(StartedSession::finalize(error.to_string(), filesystem)),
        }
    }
}

/// A running emulator that no [`SessionController`] owns yet.
pub struct StartedSession {
    instance: EmulatorInstance,
    filesystem: polymer_vfs::MountedFilesystem,
}

impl StartedSession {
    fn finalize(mut message: String, filesystem: polymer_vfs::MountedFilesystem) -> String {
        if let Err(finalization) = filesystem.finish(polymer_vfs::FinalizationReason::LaunchFailed)
        {
            message.push_str("; filesystem finalization failed: ");
            message.push_str(&finalization.to_string());
        }
        message
    }
}

struct ActiveSession {
    token: u32,
    instance: EmulatorInstance,
    audio: AudioState,
    filesystem: polymer_vfs::MountedFilesystem,
}

/// Owns the native emulator lifecycle independently from shell presentation.
#[derive(Default)]
pub struct SessionController {
    active: Option<ActiveSession>,
}

impl SessionController {
    pub fn is_active(&self, token: u32) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| active.token == token)
    }

    pub fn active_token(&self) -> Option<u32> {
        self.active.as_ref().map(|active| active.token)
    }

    pub fn has_active_session(&self) -> bool {
        self.active.is_some()
    }

    pub fn instance(&self) -> Option<&EmulatorInstance> {
        self.active.as_ref().map(|active| &active.instance)
    }

    pub fn adopt(&mut self, token: u32, started: StartedSession) -> Result<(), String> {
        let StartedSession {
            instance,
            filesystem,
        } = started;
        if self.active.is_some() {
            drop(instance);
            return Err(StartedSession::finalize(
                "another emulator instance is active".to_owned(),
                filesystem,
            ));
        }
        let audio = instance.audio_state();
        self.active = Some(ActiveSession {
            token,
            instance,
            audio,
            filesystem,
        });
        Ok(())
    }

    pub fn close(&mut self, token: u32) -> bool {
        let Some(active) = self.active.as_mut().filter(|active| active.token == token) else {
            return false;
        };
        active.instance.close();
        true
    }

    pub fn set_volume(&self, token: u32, volume: f64) -> bool {
        let Some(volume) = NormalizedVolume::new(volume as f32) else {
            return false;
        };
        let Some(active) = self.active.as_ref().filter(|active| active.token == token) else {
            return false;
        };
        active.instance.set_volume(volume);
        true
    }

    pub fn set_muted(&self, token: u32, muted: bool) -> bool {
        let Some(active) = self.active.as_ref().filter(|active| active.token == token) else {
            return false;
        };
        active.instance.set_muted(muted);
        true
    }

    /// Moves plugin channel traffic between the plugin host and hook clients, and returns the text
    /// input requests waiting for the theme.
    pub fn exchange_guest_messages(&self) -> Option<(u32, Vec<Vec<u8>>)> {
        let active = self.active.as_ref()?;
        let input = active.instance.input();
        for frame in polymer_pluginhost::channel::ChannelRequests::take() {
            input.send_control(polymer_ipc::Message::Blob {
                kind: polymer_ipc::BlobKind::ChannelRequest,
                data: frame,
            });
        }
        let mut requests = Vec::new();
        for (kind, data) in input.take_guest_blobs() {
            match kind {
                polymer_ipc::BlobKind::ChannelReply => {
                    polymer_pluginhost::channel::ChannelRequests::reply(&data)
                }
                _ => requests.push(data),
            }
        }
        requests.extend(polymer_pluginhost::channel::Prompts::take_requests());
        (!requests.is_empty()).then_some((active.token, requests))
    }

    pub fn reply_text_input(&self, token: u32, reply: &serde_json::Value) -> bool {
        let Some(active) = self.active.as_ref().filter(|active| active.token == token) else {
            return false;
        };
        polymer_pluginhost::channel::Prompts::reply(reply);
        active
            .instance
            .input()
            .reply_text_input(reply.to_string().into_bytes())
    }

    pub fn audio_change(&mut self, force: bool) -> Option<(u32, AudioState)> {
        let active = self.active.as_mut()?;
        let audio = active.instance.audio_state();
        if !force && active.audio == audio {
            return None;
        }
        active.audio = audio;
        Some((active.token, audio))
    }

    pub fn has_exited(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| matches!(active.instance.state(), InstanceState::Exited(_)))
    }

    pub fn finish(
        &mut self,
        reason: polymer_vfs::FinalizationReason,
    ) -> Result<Option<u32>, String> {
        self.take()
            .map(|session| session.finish(reason))
            .transpose()
    }

    pub fn take(&mut self) -> Option<FinishingSession> {
        let active = self.active.take()?;
        Some(FinishingSession {
            token: active.token,
            instance: active.instance,
            filesystem: active.filesystem,
        })
    }
}

/// An emulator session that no longer runs in the shell, still to be closed and finalized. Its
/// [`FinishingSession::finish`] blocks and runs on any thread.
pub struct FinishingSession {
    token: u32,
    instance: EmulatorInstance,
    filesystem: polymer_vfs::MountedFilesystem,
}

impl FinishingSession {
    pub fn finish(self, reason: polymer_vfs::FinalizationReason) -> Result<u32, String> {
        drop(self.instance);
        if let Ok(path) = polymer_vfs::VfsPathBuf::new("/User/Logs/dolphin.log") {
            let projected = self.filesystem.endpoint().project(path.as_path());
            if let Ok(log) = std::fs::read_to_string(projected) {
                tracing::info!("polymer: Dolphin log before unmount:\n{log}");
            }
        }
        self.filesystem
            .finish(reason)
            .map_err(|error| error.to_string())?;
        Ok(self.token)
    }
}

impl Drop for SessionController {
    fn drop(&mut self) {
        if let Some(active) = self.active.as_mut() {
            active.instance.close();
        }
        let _ = self.finish(polymer_vfs::FinalizationReason::Cancelled);
    }
}
