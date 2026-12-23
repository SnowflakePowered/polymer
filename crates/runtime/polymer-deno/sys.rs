use deno_core::op2;
use polymer_protocol::{BatteryStatus, GraphicsHook, NetworkStatus};
use std::sync::LazyLock;

pub static OS_IDENTIFIER: LazyLock<String> = LazyLock::new(|| {
    let os = match std::env::consts::OS {
        "windows" => "win",
        os => os,
    };
    let architecture = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        architecture => architecture,
    };
    format!("{os}-{architecture}")
});

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SystemInfo {
    os_identifier: &'static str,
    graphics_apis: &'static [GraphicsHook],
    pid: u32,
}

impl SystemInfo {
    fn current() -> Self {
        #[cfg(windows)]
        let graphics_apis = polymer_os_windows::GraphicsSupport::available();
        #[cfg(target_os = "macos")]
        let graphics_apis = polymer_os_macos::GraphicsSupport::available();
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let graphics_apis: &[GraphicsHook] = &[GraphicsHook::Vulkan, GraphicsHook::OpenGl];
        #[cfg(not(any(
            windows,
            target_os = "macos",
            target_os = "linux",
            target_os = "android"
        )))]
        let graphics_apis: &[GraphicsHook] = &[];
        Self {
            os_identifier: &OS_IDENTIFIER,
            graphics_apis,
            pid: std::process::id(),
        }
    }

    fn battery() -> Option<BatteryStatus> {
        #[cfg(windows)]
        return polymer_os_windows::SystemStatus::battery();
        #[cfg(any(target_os = "linux", target_os = "android"))]
        return Self::power_supply();
        #[cfg(not(any(windows, target_os = "linux", target_os = "android")))]
        None
    }

    /// The battery as the kernel's power supply class reports it.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn power_supply() -> Option<BatteryStatus> {
        let read = |path: &std::path::Path, name: &str| {
            std::fs::read_to_string(path.join(name))
                .map(|value| value.trim().to_owned())
                .ok()
        };
        let supplies: Vec<_> = std::fs::read_dir("/sys/class/power_supply")
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .collect();
        let battery = supplies
            .iter()
            .find(|path| read(path, "type").as_deref() == Some("Battery"))?;
        let status = read(battery, "status");
        Some(BatteryStatus {
            level: read(battery, "capacity")
                .and_then(|capacity| capacity.parse::<f32>().ok())
                .map(|capacity| capacity.clamp(0.0, 100.0) / 100.0),
            charging: status.as_deref() == Some("Charging"),
            plugged_in: supplies.iter().any(|path| {
                read(path, "type").as_deref() != Some("Battery")
                    && read(path, "online").as_deref() == Some("1")
            }),
        })
    }

    fn network() -> Option<NetworkStatus> {
        #[cfg(windows)]
        return polymer_os_windows::SystemStatus::network();
        #[cfg(not(windows))]
        None
    }
}

#[op2]
#[serde]
fn op_sys_info() -> SystemInfo {
    SystemInfo::current()
}

#[op2]
#[serde]
async fn op_sys_battery() -> Option<BatteryStatus> {
    tokio::task::spawn_blocking(SystemInfo::battery)
        .await
        .ok()
        .flatten()
}

#[op2]
#[serde]
async fn op_sys_network() -> Option<NetworkStatus> {
    tokio::task::spawn_blocking(SystemInfo::network)
        .await
        .ok()
        .flatten()
}

deno_core::extension!(polymer_sys,
    ops = [op_sys_info, op_sys_battery, op_sys_network],
    esm_entry_point = "ext:polymer_sys/97_sys.js",
    esm = [dir "js", "97_sys.js"],
);
