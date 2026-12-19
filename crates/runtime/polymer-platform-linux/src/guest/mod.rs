use crate::{
    audio::GuestAudio,
    display::PrivateDisplay,
    process::{Process, Watchdog},
};
use flatpak::FlatpakApp;
use polymer_ipc::input::host::InputIpcListener;
use polymer_platform::*;
use polymer_protocol::input::{HostInputEvent, KeyCode};
use std::{
    ffi::OsString,
    io,
    io::Read,
    path::{Path, PathBuf},
};
use zerocopy::{FromBytes, Immutable, KnownLayout, little_endian::U16};

mod flatpak;

pub struct GuestPlatform;

/// The start of an ELF header, up to the machine field.
#[derive(FromBytes, KnownLayout, Immutable)]
#[repr(C)]
struct ElfPrefix {
    magic: [u8; 4],
    class: u8,
    data: u8,
    _ident: [u8; 10],
    _kind: U16,
    machine: U16,
}

struct LinuxGuest {
    process: Process,
    display: Option<PrivateDisplay>,
    audio: GuestAudio,
    architecture: ProcessArchitecture,
    input: InputIpcListener,
    _vulkan: Option<VulkanLayer>,
    _scripts: Option<tempfile::TempDir>,
}

impl GuestPlatform {
    const EM_X86_64: u16 = 62;
    const EM_AARCH64: u16 = 183;

    pub fn launch(
        request: &GuestLaunchRequest,
        filesystem: &polymer_vfs::MountedFilesystem,
        input: InputIpcListener,
    ) -> io::Result<Box<dyn Guest>> {
        let executable = request.resolve_executable(filesystem)?;
        request
            .render_configuration
            .validate()
            .map_err(io::Error::other)?;
        let flatpak = FlatpakApp::install(Path::new(&executable))?;
        let architecture = match flatpak {
            Some(_) => Self::host(),
            None => Self::architecture(Path::new(&executable))?,
        };
        let target = match architecture {
            ProcessArchitecture::X86_64 => "x86_64-unknown-linux-gnu",
            ProcessArchitecture::Arm64 => "aarch64-unknown-linux-gnu",
        };
        let artifacts = architecture.artifact_dir(&request.artifact_root, target);
        let vulkan = request
            .hooks
            .graphics
            .contains(&GraphicsHook::Vulkan)
            .then(|| VulkanLayer::install(&artifacts.join("libpolymer_hook_vulkan_layer.so")))
            .transpose()?;
        let scripts = request.write_hook_scripts()?;
        let watchdog = Watchdog::start()?;
        let display = request
            .isolate
            .then(|| PrivateDisplay::start(&watchdog))
            .transpose()?;
        let environment = Self::environment(request, &artifacts, &vulkan, &scripts, &display)?;
        let working_directory = request
            .working_directory
            .clone()
            .or_else(|| Path::new(&executable).parent().map(Path::to_path_buf));
        let process = match &flatpak {
            Some(app) => {
                let root = filesystem
                    .endpoint()
                    .project(polymer_vfs::VfsPathBuf::root().as_path());
                let grants = [
                    (PathBuf::from(root), true),
                    (polymer_ipc::LocalSocketListener::directory(), true),
                    (artifacts.clone(), false),
                ]
                .into_iter()
                .chain(
                    scripts
                        .iter()
                        .map(|directory| (directory.path().to_owned(), false)),
                )
                .chain(
                    vulkan
                        .iter()
                        .map(|layer| (layer.environment()[0].1.clone().into(), false)),
                )
                .collect::<Vec<_>>();
                Process::spawn("flatpak", &watchdog, |command| {
                    command.env_remove("WAYLAND_DISPLAY");
                    app.configure(
                        command,
                        &grants,
                        &environment,
                        working_directory.as_deref(),
                        &request.arguments,
                    );
                })?
            }
            None => Process::spawn(&executable, &watchdog, |command| {
                command
                    .args(&request.arguments)
                    .envs(environment.iter().cloned());
                if display.is_some() {
                    command.env_remove("WAYLAND_DISPLAY");
                }
                if let Some(directory) = &working_directory {
                    command.current_dir(directory);
                }
            })?,
        };
        Ok(Box::new(LinuxGuest {
            audio: GuestAudio::start(process.membership())?,
            process,
            display,
            architecture,
            input,
            _vulkan: vulkan,
            _scripts: scripts,
        }))
    }

    /// The variables the guest sees: the request's own, Polymer's session and
    /// the hooks it loads, then the private display's.
    fn environment(
        request: &GuestLaunchRequest,
        artifacts: &Path,
        vulkan: &Option<VulkanLayer>,
        scripts: &Option<tempfile::TempDir>,
        display: &Option<PrivateDisplay>,
    ) -> io::Result<Vec<(OsString, OsString)>> {
        let graphics = &request.hooks.graphics;
        let preload = [
            graphics
                .contains(&GraphicsHook::OpenGl)
                .then(|| artifacts.join("libpolymer_hook_opengl32.so")),
            scripts
                .is_some()
                .then(|| artifacts.join("libpolymer_hook_script.so")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        let sdl3 = request
            .hooks
            .input
            .contains(&InputHook::Sdl3)
            .then(|| artifacts.join("libpolymer_hook_sdl3.so"));
        if let Some(library) = preload
            .iter()
            .chain(&sdl3)
            .find(|library| !library.is_file())
        {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("hook library is missing at {}", library.display()),
            ));
        }
        if graphics
            .iter()
            .any(|hook| !matches!(hook, GraphicsHook::Vulkan | GraphicsHook::OpenGl))
            || request
                .hooks
                .input
                .iter()
                .any(|hook| !matches!(hook, InputHook::Sdl3))
        {
            tracing::warn!("polymer: Linux guests only load the Vulkan, OpenGL and SDL3 hooks");
        }
        let isolation = if request.isolate { "1" } else { "0" };
        let mut environment = request.environment.clone();
        environment.extend(
            [
                ("POLYMER_SESSION", OsString::from(&request.session)),
                (
                    "POLYMER_RENDER_CONFIGURATION",
                    serde_json::to_string(&request.render_configuration)?.into(),
                ),
                ("POLYMER_DESKTOP_ISOLATION", isolation.into()),
            ]
            .map(|(key, value)| (key.into(), value)),
        );
        environment.extend(vulkan.iter().flat_map(VulkanLayer::environment));
        if !preload.is_empty() {
            environment.push((
                "LD_PRELOAD".into(),
                std::env::join_paths(&preload).unwrap_or_default(),
            ));
        }
        if graphics.contains(&GraphicsHook::OpenGl) {
            environment.push(("GALLIUM_DRIVER".into(), "zink".into()));
        }
        environment.extend(sdl3.map(|library| ("SDL3_DYNAMIC_API".into(), library.into())));
        environment.extend(scripts.iter().map(|directory| {
            (
                polymer_hook::config::HOOK_SCRIPTS.into(),
                directory.path().into(),
            )
        }));
        environment.extend(display.iter().flat_map(|display| {
            display
                .environment()
                .map(|(key, value)| (key.into(), value.into()))
        }));
        Ok(environment)
    }

    fn host() -> ProcessArchitecture {
        match cfg!(target_arch = "aarch64") {
            true => ProcessArchitecture::Arm64,
            false => ProcessArchitecture::X86_64,
        }
    }

    /// Linux guests run natively, so they must match the host architecture.
    /// Scripts run under an interpreter of the host's architecture.
    fn architecture(path: &Path) -> io::Result<ProcessArchitecture> {
        let host = Self::host();
        let mut header = [0u8; size_of::<ElfPrefix>()];
        let read = std::fs::File::open(path)?.read(&mut header)?;
        if header.starts_with(b"#!") {
            return Ok(host);
        }
        let elf = ElfPrefix::ref_from_bytes(&header[..])
            .ok()
            .filter(|elf| read == header.len() && elf.magic == *b"\x7fELF" && elf.class == 2)
            .filter(|elf| elf.data == 1)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "guest is not a 64-bit little-endian ELF executable",
                )
            })?;
        let architecture = match elf.machine.get() {
            Self::EM_X86_64 => ProcessArchitecture::X86_64,
            Self::EM_AARCH64 => ProcessArchitecture::Arm64,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "guest architecture is unsupported",
                ));
            }
        };
        if architecture != host {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Linux guests must match the host architecture",
            ));
        }
        Ok(architecture)
    }
}

impl LinuxGuest {
    fn send_hotkey(&self, window: GuestWindowId, chord: HotkeyChord) -> io::Result<()> {
        chord.dispatch(
            |code| match KeyCode::new(code) {
                key if key.as_str() == "Unidentified" => Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("unknown KeyboardEvent code '{code}'"),
                )),
                key => Ok(key),
            },
            |code, pressed| match &self.display {
                Some(display) => {
                    if let Err(error) = display.key(code.as_str(), pressed) {
                        tracing::warn!(%error, "polymer: could not send a hotkey to the guest");
                    }
                }
                None => self.input.publish_host_action(HostInputEvent::Key {
                    code,
                    scan_code: 0,
                    virtual_key: 0,
                    pressed,
                    repeat: false,
                    extended: false,
                    target_window: window.0,
                    timestamp_ms: 0,
                    sequence: 0,
                }),
            },
        )
    }
}

impl Guest for LinuxGuest {
    fn id(&self) -> ProcessId {
        ProcessId(self.process.id())
    }
    fn architecture(&self) -> ProcessArchitecture {
        self.architecture
    }
    fn subscribe_exit(&self) -> io::Result<ProcessExitReceiver> {
        Ok(self.process.subscribe())
    }
    fn send_input(&self, input: GuestInput) -> io::Result<()> {
        match input {
            GuestInput::Host(event) => {
                self.input.publish_host(event);
                match &self.display {
                    Some(display) => display.send(&event),
                    None => Ok(()),
                }
            }
            GuestInput::Hotkey { window, chord } => self.send_hotkey(window, chord),
        }
    }
    fn audio_state(&self) -> io::Result<AudioState> {
        Ok(self.audio.state())
    }
    fn set_volume(&self, volume: NormalizedVolume) -> io::Result<()> {
        self.audio.set_volume(volume)
    }
    fn set_muted(&self, muted: bool) -> io::Result<()> {
        self.audio.set_muted(muted)
    }
    fn terminate_tree_and_wait(&mut self) -> io::Result<()> {
        self.process.terminate()
    }
}
