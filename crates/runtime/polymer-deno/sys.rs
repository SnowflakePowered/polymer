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
        #[cfg(not(windows))]
        None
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
