mod host_gl;

use crate::{
    audio::GuestAudio,
    display::PrivateDisplay,
    process::{Process, Watchdog},
};
use host_gl::HostGl;
use polymer_ipc::input::host::InputIpcListener;
use polymer_platform::*;
use polymer_protocol::input::{HostInputEvent, KeyCode};
use std::{io, io::Read, path::Path};
use zerocopy::{FromBytes, Immutable, KnownLayout, little_endian::U16};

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
        let architecture = Self::architecture(Path::new(&executable))?;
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
        let mut preload = [
            request
                .hooks
                .graphics
                .contains(&GraphicsHook::OpenGl)
                .then(|| artifacts.join("libpolymer_hook_opengl32.so")),
            scripts
                .is_some()
                .then(|| artifacts.join("libpolymer_hook_script.so")),
            request
                .hooks
                .input
                .contains(&InputHook::Bluez)
                .then(|| artifacts.join("libpolymer_hook_bluez.so")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        let sdl3 = request
            .hooks
            .input
            .contains(&InputHook::Sdl3)
            .then(|| artifacts.join("libpolymer_hook_sdl3.so"));
        let sdl2 = request
            .hooks
            .input
            .contains(&InputHook::Sdl2)
            .then(|| artifacts.join("libpolymer_hook_sdl2.so"));
        if let Some(library) = preload
            .iter()
            .chain(&sdl3)
            .chain(&sdl2)
            .find(|library| !library.is_file())
        {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("hook library is missing at {}", library.display()),
            ));
        }
        if request.hooks.graphics.contains(&GraphicsHook::OpenGl) {
            preload.extend(HostGl::libraries().iter().cloned());
        }
        if request
            .hooks
            .graphics
            .iter()
            .any(|hook| !matches!(hook, GraphicsHook::Vulkan | GraphicsHook::OpenGl))
            || request
                .hooks
                .input
                .iter()
                .any(|hook| !matches!(hook, InputHook::Sdl3 | InputHook::Sdl2 | InputHook::Bluez))
        {
            tracing::warn!(
                "polymer: Linux guests only load the Vulkan, OpenGL, SDL2, SDL3 and BlueZ hooks"
            );
        }
        let watchdog = Watchdog::start()?;
        let display = request
            .isolate
            .then(|| PrivateDisplay::start(&watchdog))
            .transpose()?;
        let render_configuration = serde_json::to_string(&request.render_configuration)?;
        let working_directory = request
            .working_directory
            .clone()
            .or_else(|| Path::new(&executable).parent().map(Path::to_path_buf));
        let process = Process::spawn(&executable, &watchdog, |command| {
            command
                .args(&request.arguments)
                .envs(request.environment.iter().cloned())
                .env("POLYMER_SESSION", &request.session)
                .env("POLYMER_RENDER_CONFIGURATION", &render_configuration)
                .env(
                    "POLYMER_DESKTOP_ISOLATION",
                    if request.isolate { "1" } else { "0" },
                );
            if let Some(directory) = &working_directory {
                command.current_dir(directory);
            }
            if let Some(layer) = &vulkan {
                command.envs(layer.environment());
            }
            if !preload.is_empty() {
                command
                    .env(
                        "LD_PRELOAD",
                        std::env::join_paths(&preload).unwrap_or_default(),
                    )
                    .env("SHARUN_ALLOW_LD_PRELOAD", "1");
            }
            if request.hooks.graphics.contains(&GraphicsHook::OpenGl) {
                command.env("GALLIUM_DRIVER", "zink");
            }
            if let Some(library) = &sdl3 {
                command.env("SDL3_DYNAMIC_API", library);
            }
            if let Some(library) = &sdl2 {
                command.env("SDL_DYNAMIC_API", library);
            }
            if let Some(directory) = &scripts {
                command.env(polymer_hook::config::HOOK_SCRIPTS, directory.path());
            }
            if let Some(display) = &display {
                command
                    .env_remove("WAYLAND_DISPLAY")
                    .envs(display.environment());
            }
        })?;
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

    /// Linux guests run natively, so they must match the host architecture.
    /// Scripts run under an interpreter of the host's architecture.
    fn architecture(path: &Path) -> io::Result<ProcessArchitecture> {
        let host = match cfg!(target_arch = "aarch64") {
            true => ProcessArchitecture::Arm64,
            false => ProcessArchitecture::X86_64,
        };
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
    fn on_audio_change(&mut self, wake: std::sync::Arc<dyn Fn() + Send + Sync>) {
        self.audio.on_change(wake);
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
