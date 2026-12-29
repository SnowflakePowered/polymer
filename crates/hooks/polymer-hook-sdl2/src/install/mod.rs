//! SDL2 module discovery and detour ownership.
#[cfg(target_os = "linux")]
mod unix;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
pub use unix::SDL_DYNAPI_entry;
#[cfg(target_os = "linux")]
use unix::backend_module;
#[cfg(windows)]
pub use windows::PolymerInstallSdl2Hook;
#[cfg(windows)]
use windows::backend_module;

use crate::api;
use parking_lot::Mutex;
use polymer_hook::config;
use polymer_hook_input_sdl::{EventWait, Runtime};
use std::{
    ffi::c_void,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(crate) struct Sdl2TableState {
    backend: Mutex<api::Api>,
    runtime: Arc<Runtime>,
    wait: Arc<EventWait>,
    logged_attachment: AtomicBool,
    logged_enumeration: AtomicBool,
    logged_gamepad_poll: AtomicBool,
    logged_gamepad_update: AtomicBool,
}

pub(crate) struct Sdl2EntryState {
    target: api::DynapiEntryFn,
}

impl Default for Sdl2EntryState {
    fn default() -> Self {
        let module =
            backend_module().expect("SDL2 module was resolved before entry-hook installation");
        let target = unsafe { api::symbol(module, c"SDL_DYNAPI_entry") }
            .expect("SDL2 dynamic API entry target was resolved before installation");
        Self { target }
    }
}

// SDL2's dynamic API table is append-only, but its prefix is platform
// dependent: Windows builds declare four Direct3D and message-hook entries
// first. These are the preprocessed slots from SDL_dynapi_procs.h.
const PLATFORM_SLOTS: usize = if cfg!(windows) { 4 } else { 0 };
const DYNAPI_NUM_JOYSTICKS: usize = PLATFORM_SLOTS + 154;
const DYNAPI_PUMP_EVENTS: usize = PLATFORM_SLOTS + 75;
const DYNAPI_POLL_EVENT: usize = PLATFORM_SLOTS + 81;
const DYNAPI_WAIT_EVENT: usize = PLATFORM_SLOTS + 82;
const DYNAPI_WAIT_EVENT_TIMEOUT: usize = PLATFORM_SLOTS + 83;
const DYNAPI_GAME_CONTROLLER_GET_AXIS: usize = PLATFORM_SLOTS + 108;
const DYNAPI_GAME_CONTROLLER_GET_BUTTON: usize = PLATFORM_SLOTS + 112;
const DYNAPI_GAME_CONTROLLER_GET_ATTACHED: usize = PLATFORM_SLOTS + 101;
const DYNAPI_JOYSTICK_GET_ATTACHED: usize = PLATFORM_SLOTS + 162;
const DYNAPI_JOYSTICK_UPDATE: usize = PLATFORM_SLOTS + 168;

fn dynapi_entry_target() -> api::DynapiEntryFn {
    Sdl2EntryInstallation::with_state(|state| state.target)
        .expect("SDL2 entry-hook state was installed before target resolution")
}

fn create_table_state() -> Result<Sdl2TableState, &'static str> {
    let module = backend_module().ok_or("SDL2 module is not loaded")?;
    let runtime = Arc::new(Runtime::new());
    let backend = unsafe { api::Api::load(module, runtime.clone()) }
        .ok_or("SDL2 virtual joystick exports are unavailable")?;
    Ok(Sdl2TableState {
        wait: Arc::new(unsafe {
            EventWait::new(
                api::symbol(module, c"SDL_RegisterEvents").ok_or("SDL_RegisterEvents missing")?,
                api::symbol(module, c"SDL_PeepEvents").ok_or("SDL_PeepEvents missing")?,
                api::symbol(module, c"SDL_FlushEvent").ok_or("SDL_FlushEvent missing")?,
            )
        }),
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
    #![cfg_attr(windows, detour(polymer_os_windows::InlineDetour<_>))]
    #![cfg_attr(target_os = "linux", detour(polymer_hook::export::ExportDetour<_>))]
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

        #[slot = DYNAPI_WAIT_EVENT]
        #[infix(wait_event)]
        unsafe extern "C" fn wait_event_dispatch(event: *mut c_void) -> i32;

        #[slot = DYNAPI_WAIT_EVENT_TIMEOUT]
        #[infix(wait_event_timeout)]
        unsafe extern "C" fn wait_event_timeout_dispatch(event: *mut c_void, timeout_ms: i32) -> i32;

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
        state.runtime.start_receiver(&session);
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

unsafe fn wait_event(event: *mut c_void, next: WaitEventDispatchContext<'_>) -> i32 {
    i32::from(unsafe {
        next.state.wait.run(
            &next.state.runtime,
            event,
            -1,
            || poll_events(next.state),
            |_| {
                let mut chain = WaitEventDispatchContext {
                    hooks: next.hooks.clone(),
                    ..next
                };
                polymer_hook::next!(chain, event) != 0
            },
        )
    })
}

unsafe fn wait_event_timeout(
    event: *mut c_void,
    timeout_ms: i32,
    next: WaitEventTimeoutDispatchContext<'_>,
) -> i32 {
    i32::from(unsafe {
        next.state.wait.run(
            &next.state.runtime,
            event,
            timeout_ms,
            || poll_events(next.state),
            |remaining| {
                let mut chain = WaitEventTimeoutDispatchContext {
                    hooks: next.hooks.clone(),
                    ..next
                };
                polymer_hook::next!(chain, event, remaining) != 0
            },
        )
    })
}
