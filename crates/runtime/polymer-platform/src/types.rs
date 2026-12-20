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
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessExit {
    Exited { code: u32 },
    Signaled { signal: i32 },
}

pub type ProcessExitReceiver = std::sync::mpsc::Receiver<std::io::Result<ProcessExit>>;
