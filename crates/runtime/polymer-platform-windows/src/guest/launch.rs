use super::{GuestPlatform, WindowsGuest, injection::InjectionLibrary, target::TargetProcess};
use crate::executable_architecture;
use polymer_hook::config;
use polymer_platform::{GraphicsHook, Guest, GuestLaunchRequest, InputHook, VulkanLayer};
use std::{
    ffi::{CStr, OsString},
    path::Path,
};

impl GuestPlatform {
    pub fn launch(
        request: &GuestLaunchRequest,
        filesystem: &polymer_vfs::MountedFilesystem,
        input: polymer_ipc::input::host::InputIpcListener,
    ) -> std::io::Result<Box<dyn Guest>> {
        let process = Self::launch_process(request, filesystem)?;
        WindowsGuest::new(process, input).map(|guest| Box::new(guest) as Box<dyn Guest>)
    }

    fn launch_process(
        config: &GuestLaunchRequest,
        filesystem: &polymer_vfs::MountedFilesystem,
    ) -> std::io::Result<TargetProcess> {
        let command = config.resolve_executable(filesystem)?;
        let command_line = std::iter::once(command.clone())
            .chain(config.arguments.iter().cloned())
            .collect::<Vec<_>>();
        let target_architecture = executable_architecture(Path::new(&command)).ok();
        let artifact_dir = target_architecture
            .map(|architecture| Self::artifact_dir(&config.artifact_root, architecture))
            .unwrap_or_else(|| config.artifact_root.clone());
        let vulkan_manifest = config
            .hooks
            .graphics
            .contains(&GraphicsHook::Vulkan)
            .then(|| VulkanLayer::install(&artifact_dir.join("polymer_hook_vulkan_layer.dll")))
            .transpose()?;

        let mut environment = Self::hook_environment(config);
        let sdl2_runtime = artifact_dir.join("SDL2.dll");
        let sdl3_runtime = artifact_dir.join("SDL3.dll");
        if std::env::var_os("SDL_DYNAMIC_API").is_none() && sdl2_runtime.is_file() {
            environment.push((
                OsString::from("SDL_DYNAMIC_API"),
                sdl2_runtime.into_os_string(),
            ));
        }
        if std::env::var_os("SDL3_DYNAMIC_API").is_none()
            && !environment.iter().any(|(key, _)| {
                key.to_string_lossy()
                    .eq_ignore_ascii_case("SDL3_DYNAMIC_API")
            })
            && sdl3_runtime.is_file()
        {
            environment.push((
                OsString::from("SDL3_DYNAMIC_API"),
                sdl3_runtime.into_os_string(),
            ));
        }
        if let Some(manifest) = &vulkan_manifest {
            environment.extend(manifest.environment());
        }

        let hook_scripts = config.write_hook_scripts()?;
        let mut libraries = Self::hook_libraries(&config.hooks.graphics, &config.hooks.input);
        if let Some(directory) = &hook_scripts {
            environment.push((
                OsString::from(polymer_hook::config::HOOK_SCRIPTS),
                directory.path().as_os_str().to_owned(),
            ));
            libraries.push(InjectionLibrary::new(
                "Script",
                "polymer_hook_script.dll",
                c"PolymerInstallScriptHook",
            ));
        }
        let mut process = TargetProcess::launch(
            &command_line,
            &config.artifact_root,
            &environment,
            config.working_directory.as_deref(),
            config.isolate.then_some(&config.session),
            &libraries,
        )?;
        process.vulkan_manifest = vulkan_manifest;
        process.hook_scripts = hook_scripts;
        Ok(process)
    }

    fn hook_environment(runtime: &GuestLaunchRequest) -> Vec<(OsString, OsString)> {
        let mut environment = vec![
            (
                OsString::from(config::SESSION),
                OsString::from(&runtime.session),
            ),
            (OsString::from("SDL_JOYSTICK_HIDAPI"), OsString::from("0")),
            (
                OsString::from("SDL_JOYSTICK_DIRECTINPUT"),
                OsString::from("0"),
            ),
            (OsString::from("SDL_JOYSTICK_RAWINPUT"), OsString::from("0")),
            (OsString::from("SDL_JOYSTICK_WGI"), OsString::from("0")),
            (
                OsString::from("SDL_JOYSTICK_GAMEINPUT"),
                OsString::from("0"),
            ),
            (OsString::from("SDL_XINPUT_ENABLED"), OsString::from("0")),
        ];
        environment.extend(config::LOG_FILES.map(|(variable, file)| {
            (
                OsString::from(variable),
                runtime.artifact_root.join(file).into_os_string(),
            )
        }));
        environment.push((
            OsString::from(config::RENDER_CONFIGURATION),
            OsString::from(
                serde_json::to_string(&&runtime.render_configuration)
                    .expect("render configuration serializes"),
            ),
        ));
        environment.extend(runtime.environment.iter().cloned());
        environment.push((
            OsString::from(polymer_ipc::LocalSocketListener::DIRECTORY_ENV),
            polymer_ipc::LocalSocketListener::directory().into_os_string(),
        ));
        environment
    }

    fn hook_libraries(hooks: &[GraphicsHook], input_hooks: &[InputHook]) -> Vec<InjectionLibrary> {
        HOOK_LIBRARIES
            .iter()
            .filter(|(requirement, ..)| match requirement {
                HookRequirement::Always => true,
                HookRequirement::Graphics(any) => any.iter().any(|hook| hooks.contains(hook)),
                HookRequirement::Input(hook) => input_hooks.contains(hook),
            })
            .map(|&(_, name, library, export)| InjectionLibrary::new(name, library, export))
            .collect()
    }
}

enum HookRequirement {
    Always,
    Graphics(&'static [GraphicsHook]),
    Input(InputHook),
}

const HOOK_LIBRARIES: &[(HookRequirement, &str, &str, &CStr)] = &[
    (
        HookRequirement::Graphics(&[GraphicsHook::D3d11, GraphicsHook::D3d12]),
        "DXGI",
        "polymer_hook_dxgi.dll",
        c"PolymerInstallDxgiHook",
    ),
    (
        HookRequirement::Graphics(&[GraphicsHook::D3d11]),
        "D3D11",
        "polymer_hook_d3d11.dll",
        c"PolymerInstallD3d11Hook",
    ),
    (
        HookRequirement::Graphics(&[GraphicsHook::D3d12]),
        "D3D12",
        "polymer_hook_d3d12.dll",
        c"PolymerInstallD3d12Hook",
    ),
    (
        HookRequirement::Graphics(&[GraphicsHook::OpenGl]),
        "OpenGL",
        "polymer_hook_opengl32.dll",
        c"PolymerInstallOpenGlHook",
    ),
    (
        HookRequirement::Always,
        "DirectInput",
        "polymer_hook_dinput.dll",
        c"PolymerInstallDinputHook",
    ),
    (
        HookRequirement::Always,
        "Win32 input",
        "polymer_hook_win32.dll",
        c"PolymerInstallWin32Hook",
    ),
    (
        HookRequirement::Input(InputHook::BluetoothApiWin32),
        "Bluetooth HID API",
        "polymer_hook_bluetoothapi_win32.dll",
        c"PolymerInstallBluetoothApiWin32Hook",
    ),
    (
        HookRequirement::Input(InputHook::Xinput),
        "XInput",
        "polymer_hook_xinput.dll",
        c"PolymerInstallXinputHook",
    ),
    (
        HookRequirement::Input(InputHook::Sdl3),
        "SDL3",
        "polymer_hook_sdl3.dll",
        c"PolymerInstallSdl3Hook",
    ),
    (
        HookRequirement::Input(InputHook::Sdl2),
        "SDL2",
        "polymer_hook_sdl2.dll",
        c"PolymerInstallSdl2Hook",
    ),
];
