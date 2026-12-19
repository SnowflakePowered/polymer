pub use polymer_protocol::{GuestInput, GuestWindowId, HotkeyChord, ProcessId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessArchitecture {
    X86_64,
    Arm64,
}

impl ProcessArchitecture {
    pub const fn executable_suffix(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::Arm64 => "arm64",
        }
    }

    pub fn packaged_artifact_dir(
        self,
        artifact_root: &std::path::Path,
    ) -> Option<std::path::PathBuf> {
        Some(artifact_root.join(self.executable_suffix())).filter(|directory| directory.is_dir())
    }

    /// Prefers packaged artifacts, then a Cargo build for `target`, then the root itself.
    pub fn artifact_dir(
        self,
        artifact_root: &std::path::Path,
        target: &str,
    ) -> std::path::PathBuf {
        if let Some(packaged) = self.packaged_artifact_dir(artifact_root) {
            return packaged;
        }
        artifact_root
            .parent()
            .zip(artifact_root.file_name())
            .map(|(target_dir, profile)| target_dir.join(target).join(profile))
            .filter(|directory| directory.is_dir())
            .unwrap_or_else(|| artifact_root.to_path_buf())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessExit {
    Exited { code: u32 },
    Signaled { signal: i32 },
}

pub type ProcessExitReceiver = std::sync::mpsc::Receiver<std::io::Result<ProcessExit>>;
