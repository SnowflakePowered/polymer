//! SDL2-only ABI and virtual joystick adapter.

use polymer_controllers::layout::OutputLayout;
use polymer_hook_input_sdl::{BackendError, FeedbackContext, Runtime, SdlBackend};
use polymer_hook_input_sdl::{
    ConnectionState, GAMEPAD_AXIS_COUNT, GAMEPAD_BUTTON_COUNT, GamepadFrame,
};
use std::{
    ffi::{c_char, c_void},
    sync::Arc,
};
#[cfg(windows)]
use windows_sys::Win32::Foundation::HMODULE;

pub(crate) type DynapiEntryFn = unsafe extern "C" fn(u32, *mut c_void, u32) -> i32;
type AttachVirtualExFn = unsafe extern "C" fn(*const VirtualJoystickDesc) -> i32;
type AttachVirtualFn = unsafe extern "C" fn(i32, i32, i32, i32) -> i32;
type DetachVirtualFn = unsafe extern "C" fn(i32) -> i32;
type OpenFn = unsafe extern "C" fn(i32) -> *mut c_void;
type SetAxisFn = unsafe extern "C" fn(*mut c_void, i32, i16) -> i32;
type SetButtonFn = unsafe extern "C" fn(*mut c_void, i32, u8) -> i32;
type GameControllerGetJoystickFn = unsafe extern "C" fn(*mut c_void) -> *mut c_void;

const SDL_JOYSTICK_TYPE_GAMECONTROLLER: i32 = 1;
const SDL_VIRTUAL_JOYSTICK_DESC_VERSION: u16 = 1;

#[repr(C)]
struct VirtualJoystickDesc {
    version: u16,
    joystick_type: u16,
    naxes: u16,
    nbuttons: u16,
    nhats: u16,
    vendor_id: u16,
    product_id: u16,
    padding: u16,
    button_mask: u32,
    axis_mask: u32,
    name: *const c_char,
    userdata: *mut c_void,
    update: Option<unsafe extern "C" fn(*mut c_void)>,
    set_player_index: Option<unsafe extern "C" fn(*mut c_void, i32)>,
    rumble: Option<unsafe extern "C" fn(*mut c_void, u16, u16) -> i32>,
    rumble_triggers: Option<unsafe extern "C" fn(*mut c_void, u16, u16) -> i32>,
    set_led: Option<unsafe extern "C" fn(*mut c_void, u8, u8, u8) -> i32>,
    send_effect: Option<unsafe extern "C" fn(*mut c_void, *const c_void, i32) -> i32>,
}

impl VirtualJoystickDesc {
    fn polymer(userdata: *mut c_void) -> Self {
        Self {
            version: SDL_VIRTUAL_JOYSTICK_DESC_VERSION,
            joystick_type: SDL_JOYSTICK_TYPE_GAMECONTROLLER as u16,
            naxes: GAMEPAD_AXIS_COUNT as u16,
            nbuttons: GAMEPAD_BUTTON_COUNT as u16,
            nhats: 0,
            vendor_id: 0,
            product_id: 0,
            padding: 0,
            button_mask: (1 << GAMEPAD_BUTTON_COUNT) - 1,
            axis_mask: (1 << GAMEPAD_AXIS_COUNT) - 1,
            name: c"Polymer Virtual Gamepad".as_ptr(),
            userdata,
            update: None,
            set_player_index: None,
            rumble: Some(Self::rumble),
            rumble_triggers: None,
            set_led: None,
            send_effect: None,
        }
    }

    unsafe extern "C" fn rumble(userdata: *mut c_void, low: u16, high: u16) -> i32 {
        if unsafe { FeedbackContext::rumble(userdata, low, high) } == Some(true) {
            0
        } else {
            -1
        }
    }
}

enum AttachVirtual {
    Described(AttachVirtualExFn),
    Legacy(AttachVirtualFn),
}

impl AttachVirtual {
    unsafe fn load(module: Module) -> Option<Self> {
        unsafe { symbol(module, c"SDL_JoystickAttachVirtualEx") }
            .map(Self::Described)
            .or_else(|| unsafe { symbol(module, c"SDL_JoystickAttachVirtual") }.map(Self::Legacy))
    }

    unsafe fn attach(&self, description: &VirtualJoystickDesc) -> i32 {
        match self {
            Self::Described(attach) => unsafe { attach(description) },
            Self::Legacy(attach) => unsafe {
                attach(
                    i32::from(description.joystick_type),
                    i32::from(description.naxes),
                    i32::from(description.nbuttons),
                    i32::from(description.nhats),
                )
            },
        }
    }
}

pub(crate) struct Api {
    runtime: Arc<Runtime>,
    attach_virtual: AttachVirtual,
    detach_virtual: DetachVirtualFn,
    open: OpenFn,
    set_axis: SetAxisFn,
    set_button: SetButtonFn,
    game_controller_get_joystick: GameControllerGetJoystickFn,
    handles: Vec<usize>,
    indices: Vec<i32>,
    feedback: Vec<FeedbackContext>,
    connected: Vec<bool>,
}

impl Api {
    pub(crate) unsafe fn load(module: Module, runtime: Arc<Runtime>) -> Option<Self> {
        let feedback = Vec::new();
        let connected = Vec::new();
        Some(Self {
            runtime,
            attach_virtual: unsafe { AttachVirtual::load(module)? },
            detach_virtual: unsafe { symbol(module, c"SDL_JoystickDetachVirtual")? },
            open: unsafe { symbol(module, c"SDL_JoystickOpen")? },
            set_axis: unsafe { symbol(module, c"SDL_JoystickSetVirtualAxis")? },
            set_button: unsafe { symbol(module, c"SDL_JoystickSetVirtualButton")? },
            game_controller_get_joystick: unsafe {
                symbol(module, c"SDL_GameControllerGetJoystick")?
            },
            handles: Vec::new(),
            indices: Vec::new(),
            feedback,
            connected,
        })
    }

    pub(crate) fn joystick_connected(&self, joystick: *mut c_void) -> Option<bool> {
        self.handles
            .iter()
            .position(|handle| *handle == joystick as usize)
            .map(|slot| self.connected[slot])
    }

    pub(crate) fn game_controller_connected(&self, controller: *mut c_void) -> Option<bool> {
        let joystick = unsafe { (self.game_controller_get_joystick)(controller) };
        self.joystick_connected(joystick)
    }
}

impl SdlBackend for Api {
    fn rebind(&mut self, layouts: &[OutputLayout]) -> Result<(), BackendError> {
        for index in self.indices.drain(..).filter(|index| *index >= 0) {
            unsafe { (self.detach_virtual)(index) };
        }
        self.feedback = FeedbackContext::slots(&self.runtime, layouts.len());
        self.handles = vec![0; layouts.len()];
        self.indices = vec![-1; layouts.len()];
        self.connected = vec![false; layouts.len()];
        Ok(())
    }

    fn ensure_attached(&mut self, count: usize) -> Result<(), BackendError> {
        self.handles.resize(count, 0);
        self.indices.resize(count, -1);
        for slot in 0..count {
            if self.handles[slot] != 0 {
                continue;
            }
            let description = VirtualJoystickDesc::polymer(
                (&mut self.feedback[slot] as *mut FeedbackContext).cast(),
            );
            let index = unsafe { self.attach_virtual.attach(&description) };
            if index < 0 {
                return Err(BackendError("SDL2 failed to attach a virtual joystick"));
            }
            let handle = unsafe { (self.open)(index) };
            if handle.is_null() {
                return Err(BackendError("SDL2 failed to open its virtual joystick"));
            }
            self.handles[slot] = handle as usize;
            self.indices[slot] = index;
        }
        Ok(())
    }

    fn set_connected(&mut self, connection: ConnectionState) -> Result<(), BackendError> {
        let Some(connected) = self.connected.get_mut(connection.slot.index()) else {
            return Err(BackendError("SDL2 virtual gamepad slot is out of range"));
        };
        *connected = connection.connected;
        Ok(())
    }

    fn publish(&mut self, frame: GamepadFrame) -> Result<(), BackendError> {
        let handle = self.handles[frame.slot.index()] as *mut c_void;
        if handle.is_null() {
            return Err(BackendError("SDL2 virtual joystick is not attached"));
        }
        let state = if frame.connected {
            frame.state
        } else {
            Default::default()
        };
        for (axis, value) in state.sdl_axes().into_iter().enumerate() {
            if unsafe { (self.set_axis)(handle, axis as i32, value) } < 0 {
                return Err(BackendError("SDL2 rejected a virtual axis update"));
            }
        }
        for button in 0..GAMEPAD_BUTTON_COUNT {
            let pressed = ((state.buttons >> button) & 1) as u8;
            if unsafe { (self.set_button)(handle, button as i32, pressed) } < 0 {
                return Err(BackendError("SDL2 rejected a virtual button update"));
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
pub(crate) use polymer_hook::module::symbol;
#[cfg(windows)]
pub(crate) type Module = HMODULE;
#[cfg(target_os = "linux")]
pub(crate) type Module = &'static libloading::Library;
#[cfg(target_os = "linux")]
pub(crate) unsafe fn symbol<T: Copy>(module: Module, name: &std::ffi::CStr) -> Option<T> {
    unsafe {
        module
            .get::<T>(name.to_bytes_with_nul())
            .ok()
            .map(|symbol| *symbol)
    }
}
