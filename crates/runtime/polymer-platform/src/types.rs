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

/// Identifies an OS process without exposing a native process handle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(transparent)]
pub struct ProcessId(pub u32);

/// Guest-local window identity supplied by the capture protocol.
/// Only the platform backend interprets its native representation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(transparent)]
pub struct GuestWindowId(pub i64);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessExit {
    Exited { code: u32 },
    Signaled { signal: i32 },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HotkeyChord {
    pub modifiers: Vec<String>,
    pub key: String,
}

impl HotkeyChord {
    pub fn dispatch<K: Copy>(
        &self,
        resolve: impl Fn(&str) -> std::io::Result<K>,
        mut send: impl FnMut(K, bool),
    ) -> std::io::Result<()> {
        let keys = self
            .modifiers
            .iter()
            .chain(std::iter::once(&self.key))
            .map(|code| resolve(code))
            .collect::<std::io::Result<Vec<_>>>()?;
        for &key in &keys {
            send(key, true);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        for &key in keys.iter().rev() {
            send(key, false);
        }
        Ok(())
    }
}

pub enum GuestInput {
    Host(polymer_protocol::input::HostInputEvent),
    Hotkey {
        window: GuestWindowId,
        chord: HotkeyChord,
    },
}

pub type ProcessExitReceiver = std::sync::mpsc::Receiver<std::io::Result<ProcessExit>>;
