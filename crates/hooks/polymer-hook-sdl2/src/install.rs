//! SDL2 module discovery and detour ownership.

use crate::api;
use parking_lot::Mutex;
use polymer_hook::{config, module};
use polymer_hook_input_sdl::Runtime;
use std::{
    ffi::c_void,
    os::windows::ffi::OsStrExt,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use windows_sys::Win32::{Foundation::HMODULE, System::LibraryLoader::LoadLibraryW};

pub(crate) struct Sdl2TableState {
    backend: Mutex<api::Api>,
    runtime: Arc<Runtime>,
    logged_attachment: AtomicBool,
    logged_enumeration: AtomicBool,
    logged_gamepad_poll: AtomicBool,
    logged_gamepad_update: AtomicBool,
}

pub(crate) struct Sdl2EntryState {
    module: polymer_hook::__PointerKey,
    target: api::DynapiEntryFn,
}

impl Default for Sdl2EntryState {
    fn default() -> Self {
        let module =
            loaded_sdl2_module().expect("SDL2 module was resolved before entry-hook installation");
        let target = unsafe { api::symbol(module, c"SDL_DYNAPI_entry") }
            .expect("SDL2 dynamic API entry target was resolved before installation");
        Self {
            module: polymer_hook::__PointerKey::new(module.cast())
                .expect("SDL2 module was resolved as non-null"),
            target,
        }
    }
}

const SDL2_DLL: &[u16] = &[
    b'S' as u16,
    b'D' as u16,
    b'L' as u16,
    b'2' as u16,
    b'.' as u16,
    b'd' as u16,
    b'l' as u16,
    b'l' as u16,
    0,
];
const SDL2_COMPAT_DLL: &[u16] = &[
    b'S' as u16,
    b'D' as u16,
    b'L' as u16,
    b'2' as u16,
    b'-' as u16,
    b'2' as u16,
    b'.' as u16,
    b'0' as u16,
    b'.' as u16,
    b'd' as u16,
    b'l' as u16,
    b'l' as u16,
    0,
];

// SDL2's dynamic API table is append-only, but its prefix is platform
// dependent. These are the Windows-preprocessed slots from
// SDL_dynapi_procs.h in the runtime staged with this hook.
const DYNAPI_NUM_JOYSTICKS: usize = 158;
const DYNAPI_PUMP_EVENTS: usize = 79;
const DYNAPI_POLL_EVENT: usize = 85;
const DYNAPI_GAME_CONTROLLER_GET_AXIS: usize = 112;
const DYNAPI_GAME_CONTROLLER_GET_BUTTON: usize = 116;
const DYNAPI_GAME_CONTROLLER_GET_ATTACHED: usize = 105;
const DYNAPI_JOYSTICK_GET_ATTACHED: usize = 166;
const DYNAPI_JOYSTICK_UPDATE: usize = 172;

fn dynapi_entry_target() -> api::DynapiEntryFn {
    Sdl2EntryInstallation::with_state(|state| state.target)
        .expect("SDL2 entry-hook state was installed before target resolution")
}

fn create_table_state() -> Result<Sdl2TableState, &'static str> {
    let module = Sdl2EntryInstallation::with_state(|state| state.module)
        .ok_or("SDL2 entry-hook state is not installed")?
        .as_ptr();
    let runtime = Arc::new(Runtime::new());
    let backend = unsafe { api::Api::load(module, runtime.clone()) }
        .ok_or("SDL2 virtual joystick exports are unavailable")?;
    Ok(Sdl2TableState {
        backend: Mutex::new(backend),
        runtime,
        logged_attachment: AtomicBool::new(false),
        logged_enumeration: AtomicBool::new(false),
        logged_gamepad_poll: AtomicBool::new(false),
        logged_gamepad_update: AtomicBool::new(false),
    })
}

polymer_hook::chain_hooks! {
    #![order(reverse)]
    #![detour(polymer_platform_windows::InlineDetour<_>)]
    #[installer(state = Sdl2EntryState)]
    pub(crate) struct Sdl2EntryInstallation;

    #[trampoline]
    #[terminal(installed(target = dynapi_entry_target()), fallback = -1)]
    #[postfix(captured_dynapi_table(table, tablesize, result))]
    unsafe extern "C" fn dynapi_entry(
        apiver: u32,
        table: *mut c_void,
        tablesize: u32,
    ) -> i32;
}

polymer_hook::function_table_hook! {
    #[state: Sdl2TableState = create_table_state()?]
    pub(crate) struct Sdl2DynapiHook {
        const MINIMUM_SLOTS: usize = DYNAPI_JOYSTICK_UPDATE + 1;

        #[slot = DYNAPI_PUMP_EVENTS]
        #[prefix(|next| poll_events(
            next.state,
        ))]
        unsafe extern "C" fn pump_events_dispatch();

        #[slot = DYNAPI_POLL_EVENT]
        #[prefix(|next| poll_events(
            next.state,
        ))]
        unsafe extern "C" fn poll_event_dispatch(event: *mut c_void) -> i32;

        #[slot = DYNAPI_NUM_JOYSTICKS]
        #[infix(enumerate_joysticks)]
        unsafe extern "C" fn num_joysticks_dispatch() -> i32;

        #[slot = DYNAPI_GAME_CONTROLLER_GET_AXIS]
        #[prefix(|next| flush_gamepads(
            next.state,
        ))]
        unsafe extern "C" fn game_controller_get_axis_dispatch(
            controller: *mut c_void,
            axis: i32,
        ) -> i16;

        #[slot = DYNAPI_GAME_CONTROLLER_GET_ATTACHED]
        #[infix(game_controller_attached)]
        unsafe extern "C" fn game_controller_get_attached_dispatch(
            controller: *mut c_void,
        ) -> i32;

        #[slot = DYNAPI_JOYSTICK_GET_ATTACHED]
        #[infix(joystick_attached)]
        unsafe extern "C" fn joystick_get_attached_dispatch(
            joystick: *mut c_void,
        ) -> i32;

        #[slot = DYNAPI_GAME_CONTROLLER_GET_BUTTON]
        #[prefix(|next| flush_gamepads(
            next.state,
        ))]
        unsafe extern "C" fn game_controller_get_button_dispatch(
            controller: *mut c_void,
            button: i32,
        ) -> u8;

        #[slot = DYNAPI_JOYSTICK_UPDATE]
        #[prefix(|next| flush_gamepads(
            next.state,
        ))]
        unsafe extern "C" fn joystick_update_dispatch();
    }
}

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
    if let Some(module) = loaded_sdl2_module()
        && (unsafe { api::symbol::<api::DynapiEntryFn>(module, c"SDL_DYNAPI_entry") }).is_some()
    {
        install();
    }
}

fn loaded_sdl2_module() -> Option<HMODULE> {
    dynamic_api_runtime()
        .and_then(|path| module::loaded(&path))
        .or_else(|| module::loaded(SDL2_DLL))
        .or_else(|| module::loaded(SDL2_COMPAT_DLL))
}

fn install() {
    if Sdl2EntryInstallation::install().is_err() {
        tracing::debug!("failed to enable SDL2 dynamic API detour");
        return;
    }
    tracing::debug!("installed SDL2 virtual gamepad hooks");
}

unsafe fn captured_dynapi_table(
    table: *mut c_void,
    tablesize: u32,
    result: i32,
    _context: &DynapiEntryContext<'_>,
) {
    if result < 0 || table.is_null() {
        return;
    }
    let state = match unsafe { Sdl2DynapiHook::install(table, tablesize) } {
        Ok(state) => state,
        Err(error) => {
            tracing::debug!(message = %(error));
            return;
        }
    };
    if let Ok(session) = config::session() {
        state.runtime.start_receiver(format!("{session}-input"));
    }
    tracing::debug!("patched SDL2 dynamic API gamepad entries");
}

unsafe fn enumerate_joysticks(mut next: NumJoysticksDispatchContext<'_>) -> i32 {
    prepare_joysticks(next.state);
    // Virtual joysticks are appended to SDL's existing device list. Returning
    // only the virtual-device count makes callers inspect the wrong indices
    // whenever the process already has a physical joystick.
    let log_enumeration = !next.state.logged_enumeration.swap(true, Ordering::AcqRel);
    let count = polymer_hook::next!(next);
    if log_enumeration {
        tracing::debug!("enumerated {count} SDL2 joystick(s)");
    }
    count
}

unsafe fn game_controller_attached(
    controller: *mut c_void,
    mut next: GameControllerGetAttachedDispatchContext<'_>,
) -> i32 {
    flush_gamepads(next.state);
    if let Some(connected) = next
        .state
        .backend
        .lock()
        .game_controller_connected(controller)
    {
        return i32::from(connected);
    }
    polymer_hook::next!(next, controller)
}

unsafe fn joystick_attached(
    joystick: *mut c_void,
    mut next: JoystickGetAttachedDispatchContext<'_>,
) -> i32 {
    flush_gamepads(next.state);
    if let Some(connected) = next.state.backend.lock().joystick_connected(joystick) {
        return i32::from(connected);
    }
    polymer_hook::next!(next, joystick)
}

fn announce_joysticks(state: &Sdl2TableState) {
    prepare_joysticks(state);
    if !state.logged_attachment.swap(true, Ordering::AcqRel) {
        tracing::debug!("announced SDL2 virtual gamepads through the event queue");
    }
}

fn poll_events(state: &Sdl2TableState) {
    announce_joysticks(state);
    flush_gamepads(state);
}

fn prepare_joysticks(state: &Sdl2TableState) {
    let mut backend = state.backend.lock();
    if let Err(error) = state.runtime.prepare_enumeration(&mut *backend) {
        tracing::debug!(message = %(error.0));
    }
}

fn flush_gamepads(state: &Sdl2TableState) {
    if !state.logged_gamepad_poll.swap(true, Ordering::AcqRel) {
        tracing::debug!("target first polled the virtual gamepad");
    }
    let mut backend = state.backend.lock();
    if state.runtime.flush(&mut *backend)
        && !state.logged_gamepad_update.swap(true, Ordering::AcqRel)
    {
        tracing::debug!("forwarded the first virtual gamepad update");
    }
}
