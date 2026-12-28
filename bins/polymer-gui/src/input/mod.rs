use polymer_config::input::InputConfiguration;
use polymer_controllers::ControllerTopology;
use polymer_input::{HostInputEvent, InputHub, KeyCode};
use polymer_ipc::input::host::InputIpcListener;
use polymer_ipc::input::host::RawHidChannel;
use polymer_renderer::egui::InputDiagnostics;
use polymer_renderer::{input::PointerRoutingState, pointer::PointerProjector};
use polymer_runtime::ControllerManager;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

#[cfg_attr(target_os = "android", path = "bluetooth/android.rs")]
mod bluetooth;
mod controllers;
mod hooks;
mod keyboard;
mod pointer;
#[cfg(target_os = "linux")]
pub(crate) use bluetooth::BluetoothAssignment;
use bluetooth::BluetoothUi;

const DOM_MK_SHIFT: u32 = 0x0004;
const DOM_MK_CONTROL: u32 = 0x0008;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum InputPriority {
    Game,
    Ui,
}

pub(crate) struct InputPublication {
    pub diagnostics: InputDiagnostics,
    pub api_state: Option<serde_json::Value>,
}

pub(crate) struct InputConfigurationPublication {
    pub configuration: serde_json::Value,
    pub layouts: serde_json::Value,
}

struct PublicationWake {
    pending: AtomicBool,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl PublicationWake {
    fn request(&self) {
        if !self.pending.swap(true, Ordering::AcqRel) {
            (self.wake)();
        }
    }
}

impl polymer_input::InputListener for PublicationWake {
    fn on_input(&self, _: polymer_input::InputEvent<'_>) {
        self.request();
    }
}

pub(crate) struct InputRouter {
    publication: Arc<PublicationWake>,
    _publication_listener: polymer_input::ListenerHandle,
    discovering: bool,
    hub: InputHub,
    pub(crate) controllers: ControllerManager,
    controller_api: polymer_runtime::ControllerApiState,
    listener: Option<InputIpcListener>,
    #[cfg(not(target_os = "android"))]
    _sdl: Arc<polymer_input_sdl3::Sdl3Backend>,
    #[cfg(not(target_os = "android"))]
    bluetooth: Arc<polymer_input_bluetooth::BluetoothBackend>,
    bluetooth_ui: BluetoothUi,
    topology: Option<polymer_controllers::topology::InputTopology>,
    keyboard: keyboard::KeyboardInput,
    mouse_buttons: u8,
    pointer_routing: PointerRoutingState,
    pointer_projectors: Vec<PointerProjector>,
    pointer_revisions: Vec<Option<u64>>,
    priority: InputPriority,
    cursor: (f64, f64),
    dom_mouse_keys: u32,
    dom_alt_key: bool,
    next_publish: Instant,
    last_controller_api_revision: u64,
    input_hooks: Vec<polymer_runtime::InputHook>,
    input_namespace: String,
    raw_hid: Vec<RawHidChannel>,
    retain_raw_hid: bool,
    reopen_raw_hid: bool,
}

impl InputRouter {
    pub fn hub(&self) -> &InputHub {
        &self.hub
    }

    pub async fn runtime(
        hub: InputHub,
        controller_api: polymer_runtime::ControllerApiState,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let publication = Arc::new(PublicationWake {
            pending: AtomicBool::new(true),
            wake: Box::new(wake),
        });
        let directories =
            polymer_library::Directories::discover().map_err(|error| error.to_string())?;
        #[cfg(not(target_os = "android"))]
        let (sdl, bluetooth, mut bluetooth_ui) = {
            let held_devices = Arc::<dashmap::DashSet<String>>::default();
            let sdl = Arc::new(
                polymer_input_sdl3::Sdl3Backend::new(polymer_input_sdl3::Sdl3Config {
                    held_devices: held_devices.clone(),
                    ..Default::default()
                })
                .map_err(|error| error.to_string())?,
            );
            hub.register_backend(sdl.clone())
                .map_err(|error| error.to_string())?;
            let bluetooth_store = polymer_bluetooth::store::SqliteControllerStore::open(
                directories.storage().join("input.db"),
            )
            .await
            .map_err(|error| error.to_string())?;
            let bluetooth_config = polymer_bluetooth::ManagerConfig {
                #[cfg(target_os = "linux")]
                bredr_adapter: BluetoothAssignment::open(&directories)
                    .adapter()
                    .map(polymer_bluetooth::transport::bredr::hci::AdapterSelector::from_address),
                store: Arc::new(bluetooth_store),
                held_devices,
                ..Default::default()
            };
            let bluetooth = Arc::new(
                polymer_input_bluetooth::BluetoothBackend::start(bluetooth_config)
                    .await
                    .map_err(|error| error.to_string())?,
            );
            let bluetooth_ui = BluetoothUi::new(&bluetooth);
            let mut events = bluetooth.discovery();
            let listener = Arc::downgrade(&publication);
            tokio::spawn(async move {
                while !matches!(
                    events.recv().await,
                    Err(tokio::sync::broadcast::error::RecvError::Closed)
                ) {
                    let Some(listener) = listener.upgrade() else {
                        break;
                    };
                    listener.request();
                }
            });
            hub.register_backend(bluetooth.clone())
                .map_err(|error| error.to_string())?;
            (sdl, bluetooth, bluetooth_ui)
        };
        #[cfg(target_os = "android")]
        let mut bluetooth_ui = {
            hub.register_backend(polymer_input_android::AndroidInputBackend::shared())
                .map_err(|error| error.to_string())?;
            BluetoothUi::start(Arc::downgrade(&publication))
        };
        let controller_manager = ControllerManager::open(
            directories.storage().join("input.db"),
            controller_api.controller_profiles(),
            hub.clone(),
        )
        .await?;
        let mut controllers = controller_manager.snapshot();
        bluetooth_ui.merge(&mut controllers);
        controller_api.publish(&controllers, controller_manager.assignment_snapshot());
        Ok(Self {
            _publication_listener: hub.add_listener(publication.clone()),
            publication,
            discovering: false,
            hub,
            controllers: controller_manager,
            controller_api,
            listener: None,
            #[cfg(not(target_os = "android"))]
            _sdl: sdl,
            #[cfg(not(target_os = "android"))]
            bluetooth,
            bluetooth_ui,
            topology: None,
            keyboard: keyboard::KeyboardInput::default(),
            mouse_buttons: 0,
            pointer_routing: PointerRoutingState::new(Instant::now()),
            pointer_projectors: (0..8)
                .map(|_| PointerProjector::new(Instant::now()))
                .collect(),
            pointer_revisions: vec![None; 8],
            priority: InputPriority::Ui,
            cursor: (0.0, 0.0),
            dom_mouse_keys: 0,
            dom_alt_key: false,
            next_publish: Instant::now(),
            last_controller_api_revision: 0,
            input_hooks: Vec::new(),
            input_namespace: String::new(),
            raw_hid: Vec::new(),
            retain_raw_hid: false,
            reopen_raw_hid: false,
        })
    }

    pub fn configuration_snapshot(&self) -> InputConfiguration {
        self.controllers.configuration()
    }

    #[cfg(target_os = "android")]
    pub async fn shutdown(&self) {}

    #[cfg(not(target_os = "android"))]
    pub async fn shutdown(&self) {
        let manager = self.bluetooth.manager();
        // Let hardware cleanup finish even if the GUI stops waiting.
        let shutdown = tokio::spawn(async move {
            manager
                .actor
                .send(polymer_bluetooth::manager::Shutdown)
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result.map_err(|error| error.to_string()))
        });
        let result = tokio::time::timeout(
            polymer_bluetooth::manager::COMMAND_RESPONSE_TIMEOUT,
            shutdown,
        )
        .await
        .map_err(|error| error.to_string())
        .and_then(|result| result.map_err(|error| error.to_string()))
        .and_then(|result| result);
        if let Err(error) = result {
            tracing::warn!(%error, "failed to shut down Bluetooth controllers cleanly");
        }
    }

    pub fn applied_controller_topology(&self) -> Option<ControllerTopology> {
        self.controllers.applied().cloned()
    }

    pub fn layouts(&self) -> &'static [polymer_controllers::layout::InputLayout] {
        polymer_controllers::layout::InputLayout::all()
    }

    pub fn configuration_publication(&self) -> InputConfigurationPublication {
        InputConfigurationPublication {
            configuration: serde_json::to_value(self.configuration_snapshot()).unwrap_or_default(),
            layouts: serde_json::to_value(self.layouts()).unwrap_or_default(),
        }
    }

    pub fn configuration_result(result: Result<InputConfiguration, String>) -> serde_json::Value {
        match result {
            Ok(configuration) => serde_json::json!({"ok": true, "configuration": configuration}),
            Err(error) => serde_json::json!({"ok": false, "error": error}),
        }
    }

    pub fn attach(&mut self, listener: InputIpcListener) {
        listener.attach(&self.hub);
        if let Some(topology) = &self.topology {
            let _ = listener.publish_topology(topology);
        }
        self.listener = Some(listener);
        if let Some(topology) = self.controllers.applied().cloned() {
            let _ = self.rebuild_input_hooks(&topology);
        }
    }

    pub fn detach(&mut self) {
        self.listener.take();
    }

    pub fn add_mouse_delta(&self, delta_x: f64, delta_y: f64) {
        if self.priority == InputPriority::Game {
            self.hub.publish_host(HostInputEvent::MouseMotion {
                dx: delta_x,
                dy: delta_y,
            });
        }
    }

    pub fn route_game_key(&mut self, key: &str, pressed: bool) -> bool {
        let code = KeyCode::new(key);
        self.keyboard.sample.keys.set(code.as_str(), pressed);
        self.hub.publish_host(HostInputEvent::Key {
            code,
            scan_code: 0,
            virtual_key: 0,
            pressed,
            repeat: false,
            extended: false,
            target_window: 0,
            timestamp_ms: 0,
            sequence: 0,
        });
        code.as_str() != "Unidentified"
    }

    pub fn game_key_down(&self, key: &str) -> bool {
        self.keyboard.sample.keys.contains(KeyCode::new(key))
    }

    pub const fn priority(&self) -> InputPriority {
        self.priority
    }

    pub fn replace_priority(&mut self, priority: InputPriority) -> InputPriority {
        std::mem::replace(&mut self.priority, priority)
    }

    pub const fn cursor(&self) -> (f64, f64) {
        self.cursor
    }

    pub fn set_cursor(&mut self, x: f64, y: f64) {
        self.cursor = (x, y);
        self.pointer_routing.set_cursor(x, y);
    }

    pub const fn mouse_buttons(&self) -> u8 {
        self.mouse_buttons
    }
    pub const fn dom_shift_key(&self) -> bool {
        self.dom_mouse_keys & DOM_MK_SHIFT != 0
    }
    pub const fn dom_control_key(&self) -> bool {
        self.dom_mouse_keys & DOM_MK_CONTROL != 0
    }
    pub const fn dom_alt_key(&self) -> bool {
        self.dom_alt_key
    }

    pub fn set_modifiers(&mut self, alt: bool, shift: bool, control: bool) {
        self.dom_alt_key = alt;
        Self::set_flag(&mut self.dom_mouse_keys, DOM_MK_SHIFT, shift);
        Self::set_flag(&mut self.dom_mouse_keys, DOM_MK_CONTROL, control);
    }

    pub fn ui_buttons_active(&self) -> bool {
        self.mouse_buttons != 0
    }
    pub fn captured_connection(&self) -> Option<u64> {
        self.pointer_routing.captured_connection()
    }
    pub fn has_active_pointer_sequence(&self) -> bool {
        self.captured_connection().is_some() || self.ui_buttons_active()
    }

    pub fn set_game_input_enabled(&self, enabled: bool) {
        if let Some(listener) = &self.listener {
            listener.set_forwarding(enabled, &self.hub);
        }
    }
    pub fn clear_guest_input_state(&mut self) {
        self.keyboard.sample = Default::default();
        self.hub.publish_host(HostInputEvent::FocusLost);
    }

    pub fn focus_lost_buttons(&self) -> Vec<(u16, u8)> {
        (0..5)
            .filter_map(|button| {
                let flag = 1 << button;
                (self.mouse_buttons & flag != 0).then_some((button, flag))
            })
            .collect()
    }

    pub fn finish_focus_lost(&mut self) {
        self.keyboard.sample = Default::default();
        self.mouse_buttons = 0;
        self.dom_mouse_keys = 0;
        self.dom_alt_key = false;
        self.hub.publish_host(HostInputEvent::FocusLost);
    }

    pub fn request_publication(&self) {
        self.publication.request();
    }

    pub fn next_publication(&self) -> Option<Instant> {
        use polymer_controllers::topology::{PointerMode, PointerSource};
        let active = self.publication.pending.load(Ordering::Acquire)
            || self.discovering
            || (self.priority == InputPriority::Game
                && self.topology.as_ref().is_some_and(|t| {
                    t.ports.iter().any(|port| {
                        port.pointer.mode == PointerMode::AbsoluteScreen
                            && !matches!(
                                port.pointer.source,
                                PointerSource::None | PointerSource::HostMouse
                            )
                    })
                }));
        active.then_some(self.next_publish)
    }

    pub fn publication_due(&mut self, now: Instant) -> bool {
        if self.next_publication().is_none_or(|next| now < next) {
            false
        } else {
            self.publication.pending.swap(false, Ordering::AcqRel);
            self.next_publish = now + Duration::from_millis(16);
            true
        }
    }

    pub fn set_mouse_button(&mut self, flag: u8, pressed: bool) -> u8 {
        let previous = self.mouse_buttons;
        if pressed {
            self.mouse_buttons |= flag;
        } else {
            self.mouse_buttons &= !flag;
        }
        previous
    }

    fn set_flag(flags: &mut u32, flag: u32, enabled: bool) {
        if enabled {
            *flags |= flag;
        } else {
            *flags &= !flag;
        }
    }
}
