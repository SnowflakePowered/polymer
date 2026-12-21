use super::*;
use polymer_hook::module;
use std::os::windows::ffi::OsStrExt;
use windows_sys::{
    Win32::{Foundation::HMODULE, System::LibraryLoader::LoadLibraryW},
    core::PCWSTR,
    w,
};

const SDL2_DLL: PCWSTR = w!("SDL2.dll");
const SDL2_COMPAT_DLL: PCWSTR = w!("SDL2-2.0.dll");

#[unsafe(no_mangle)]
/// Installs the SDL2 virtual-gamepad hooks into the current process.
///
/// # Safety
///
/// The caller must invoke this only after the DLL has been loaded into a
/// Windows process whose module list and dynamic API table are valid.
pub unsafe extern "system" fn PolymerInstallSdl2Hook() -> i32 {
    polymer_hook::telemetry::init_file_tracing(config::log_file(config::SDL_LOG_FILE));
    preload_dynamic_api();
    discover_loaded_module();
    0
}

fn dynamic_api_runtime() -> Option<Vec<u16>> {
    let path = std::env::var_os("SDL_DYNAMIC_API")?;
    Some(path.encode_wide().chain(Some(0)).collect())
}

fn preload_dynamic_api() {
    let Some(wide) = dynamic_api_runtime() else {
        return;
    };
    if unsafe { LoadLibraryW(wide.as_ptr()) }.is_null() {
        tracing::debug!("failed to preload SDL_DYNAMIC_API runtime");
    }
}

fn discover_loaded_module() {
    if let Some(module) = backend_module()
        && (unsafe { api::symbol::<api::DynapiEntryFn>(module, c"SDL_DYNAPI_entry") }).is_some()
    {
        install();
    }
}

pub(super) fn backend_module() -> Option<HMODULE> {
    dynamic_api_runtime()
        .and_then(|path| unsafe { module::loaded(path.as_ptr()) })
        .or_else(|| unsafe { module::loaded(SDL2_DLL) })
        .or_else(|| unsafe { module::loaded(SDL2_COMPAT_DLL) })
}

fn install() {
    if Sdl2EntryInstallation::install().is_err() {
        tracing::debug!("failed to enable SDL2 dynamic API detour");
        return;
    }
    tracing::debug!("installed SDL2 virtual gamepad hooks");
}
