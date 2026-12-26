use crate::{java::Java, process::Process};
use polymer_ipc::{LocalSocketListener, input::host::InputIpcListener};
use polymer_platform::*;
use polymer_protocol::input::{HostInputEvent, KeyCode};
use polymer_vfs::OpenOptions;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
    net::sockopt::socket_peercred,
};
use std::{
    io,
    os::{fd::AsRawFd, unix::net::UnixListener},
    path::PathBuf,
    time::{Duration, Instant},
};

pub struct GuestPlatform;

struct AndroidGuest {
    process: Process,
    input: InputIpcListener,
    _scripts: Option<tempfile::TempDir>,
}

/// The socket a session's guest process connects to once `libpolymer_guest.so` loads, which tells
/// the launcher its PID: the kernel reports the peer's, so the guest's word is not needed.
struct Hello {
    listener: UnixListener,
    path: PathBuf,
}

impl Hello {
    fn bind(session: &str) -> io::Result<Self> {
        let path = LocalSocketListener::path(&format!("{session}-hello"))?;
        Ok(Self {
            listener: UnixListener::bind(&path)?,
            path,
        })
    }

    /// The PID of the first process to connect within `timeout`.
    fn wait(&self, timeout: Duration) -> io::Result<i32> {
        let deadline = Instant::now() + timeout;
        let mut descriptors = [PollFd::new(&self.listener, PollFlags::IN)];
        loop {
            let left = Timespec::try_from(deadline.saturating_duration_since(Instant::now()))
                .map_err(io::Error::other)?;
            match poll(&mut descriptors, Some(&left)) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "the guest process did not start",
                    ));
                }
                Ok(_) => break,
                Err(Errno::INTR) => continue,
                Err(error) => return Err(error.into()),
            }
        }
        let (stream, _) = self.listener.accept()?;
        Ok(socket_peercred(&stream)?.pid.as_raw_nonzero().get())
    }
}

impl Drop for Hello {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl GuestPlatform {
    const SLOT: i32 = 0;
    const START_TIMEOUT: Duration = Duration::from_secs(10);

    pub fn launch(
        request: &GuestLaunchRequest,
        filesystem: &polymer_vfs::MountedFilesystem,
        input: InputIpcListener,
    ) -> io::Result<Box<dyn Guest>> {
        let intent = request.intent.as_ref().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "Android guests start from an intent",
            )
        })?;
        request.resolve_executable(filesystem)?;
        let apk = Self::host_file(request, filesystem)?;
        let endpoint = filesystem.endpoint();
        let scripts = request.write_hook_scripts()?;
        let hello = Hello::bind(&request.session)?;
        Java::launch(
            Self::SLOT,
            request,
            intent,
            &apk,
            endpoint,
            &hello.path,
            scripts.as_ref().map(tempfile::TempDir::path),
            request.adopt_package_id,
            request.bypass_license_check,
        )?;
        Ok(Box::new(AndroidGuest {
            process: Process::watch(Self::SLOT, hello.wait(Self::START_TIMEOUT)?)?,
            input,
            _scripts: scripts,
        }))
    }

    /// The class loader opens the APK itself, so it needs the host file the
    /// mounted executable is bound to.
    fn host_file(
        request: &GuestLaunchRequest,
        filesystem: &polymer_vfs::MountedFilesystem,
    ) -> io::Result<PathBuf> {
        let file = filesystem
            .filesystem()
            .open(
                &request.executable,
                OpenOptions {
                    read: true,
                    ..Default::default()
                },
            )
            .map_err(io::Error::other)?;
        let host = file.host_file(false).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::Unsupported,
                "the guest APK is not bound to a host file",
            )
        })?;
        std::fs::read_link(format!("/proc/self/fd/{}", host.as_raw_fd()))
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
    fn send_input(&self, input: GuestInput) -> io::Result<()> {
        let (window, chord) = match input {
            GuestInput::Host(event) => {
                self.input.publish_host(event);
                return Ok(());
            }
            GuestInput::Hotkey { window, chord } => (window, chord),
        };
        chord.dispatch(
            |code| match KeyCode::new(
                match code {
                    "Control" | "Shift" | "Alt" | "Meta" => format!("{code}Left"),
                    code => code.to_owned(),
                }
                .as_str(),
            ) {
                key if key.as_str() == "Unidentified" => Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("unknown KeyboardEvent code '{code}'"),
                )),
                key => Ok(key),
            },
            |code, pressed| {
                self.input.publish_host_action(HostInputEvent::Key {
                    code,
                    scan_code: 0,
                    virtual_key: 0,
                    pressed,
                    repeat: false,
                    extended: false,
                    target_window: window.0,
                    timestamp_ms: 0,
                    sequence: 0,
                })
            },
        )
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
