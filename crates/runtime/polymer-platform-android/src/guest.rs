use crate::{java::Java, process::Process};
use polymer_ipc::input::host::InputIpcListener;
use polymer_platform::*;
use polymer_vfs::OpenOptions;
use std::{io, os::fd::AsRawFd, path::PathBuf, time::Duration};

pub struct GuestPlatform;

struct AndroidGuest {
    process: Process,
    _input: InputIpcListener,
}

impl GuestPlatform {
    const SLOT: i32 = 0;
    const START_TIMEOUT: Duration = Duration::from_secs(10);

    pub fn launch(
        request: &GuestLaunchRequest,
        filesystem: &polymer_vfs::MountedFilesystem,
        input: InputIpcListener,
    ) -> io::Result<Box<dyn Guest>> {
        let intent = request
            .intent
            .as_ref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Android guests start from an intent"))?;
        request.resolve_executable(filesystem)?;
        let apk = Self::host_file(request, filesystem)?;
        let process = Self::process_name()?;
        let previous = Process::find(&process, None, Duration::ZERO).ok();
        let endpoint = filesystem.endpoint();
        let restarted = Java::launch(Self::SLOT, request, intent, &apk, endpoint)?;
        let pid = Process::find(&process, previous.filter(|_| restarted), Self::START_TIMEOUT)?;
        Ok(Box::new(AndroidGuest {
            process: Process::watch(pid)?,
            _input: input,
        }))
    }

    /// The class loader opens the APK itself, so it needs the host file the
    /// mounted executable is bound to.
    fn host_file(request: &GuestLaunchRequest, filesystem: &polymer_vfs::MountedFilesystem) -> io::Result<PathBuf> {
        let file = filesystem
            .filesystem()
            .open(&request.executable, OpenOptions { read: true, ..Default::default() })
            .map_err(io::Error::other)?;
        let host = file
            .host_file(false)
            .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "the guest APK is not bound to a host file"))?;
        std::fs::read_link(format!("/proc/self/fd/{}", host.as_raw_fd()))
    }

    fn process_name() -> io::Result<String> {
        let command = std::fs::read("/proc/self/cmdline")?;
        let own = command.split(|byte| *byte == 0).next().unwrap_or_default();
        Ok(format!("{}:guest{}", String::from_utf8_lossy(own), Self::SLOT))
    }
}

impl Guest for AndroidGuest {
    fn id(&self) -> ProcessId {
        ProcessId(self.process.id())
    }
    fn architecture(&self) -> ProcessArchitecture {
        ProcessArchitecture::Arm64
    }
    fn subscribe_exit(&self) -> io::Result<ProcessExitReceiver> {
        Ok(self.process.subscribe())
    }
    fn send_input(&self, _input: GuestInput) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Android guests take input through their slot listener"))
    }
    fn audio_state(&self) -> io::Result<AudioState> {
        Ok(AudioState::default())
    }
    fn set_volume(&self, _volume: NormalizedVolume) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn set_muted(&self, _muted: bool) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn terminate_tree_and_wait(&mut self) -> io::Result<()> {
        self.process.terminate()
    }
}

impl Drop for AndroidGuest {
    fn drop(&mut self) {
        let _ = self.process.terminate();
    }
}
