use super::*;
pub(super) fn backend_module() -> Option<api::Module> {
    static MODULE: std::sync::OnceLock<Option<libloading::Library>> = std::sync::OnceLock::new();
    MODULE
        .get_or_init(|| {
            let library = unsafe { libloading::Library::new("libSDL2-2.0.so.0").ok()? };
            let entry = unsafe {
                library
                    .get::<api::DynapiEntryFn>(b"SDL_DYNAPI_entry\0")
                    .ok()?
            };
            if std::ptr::fn_addr_eq(*entry, SDL_DYNAPI_entry as api::DynapiEntryFn) {
                return None;
            }
            Some(library)
        })
        .as_ref()
}

#[unsafe(no_mangle)]
/// SDL loads this export through SDL_DYNAMIC_API before its first API call.
///
/// # Safety
/// The table must be writable for `tablesize` bytes, as required by SDL's ABI.
pub unsafe extern "C" fn SDL_DYNAPI_entry(apiver: u32, table: *mut c_void, tablesize: u32) -> i32 {
    polymer_hook::telemetry::init_file_tracing(config::log_file(config::SDL_LOG_FILE));
    if table.is_null()
        || (tablesize as usize) < (DYNAPI_JOYSTICK_UPDATE + 1) * std::mem::size_of::<usize>()
    {
        return -1;
    }
    if backend_module().is_none() || Sdl2EntryInstallation::install().is_err() {
        eprintln!("Polymer SDL2: cannot install the dynamic API hook");
        return -1;
    }
    unsafe { dynapi_entry(apiver, table, tablesize) }
}
