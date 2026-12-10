mod host;
mod state;
mod subscriber;
mod topology;

pub use host::HostState;
pub use topology::TopologyGuard;

use parking_lot::{RwLock, RwLockReadGuard};
use polymer_protocol::input::{DeviceState, Feedback, GamepadReport};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub struct HookInputSlot {
    started: AtomicBool,
    input: RwLock<Option<Arc<HookInput>>>,
}

impl HookInputSlot {
    pub fn start(&self, session: &str) -> bool {
        if self.started.swap(true, Ordering::AcqRel) {
            return false;
        }
        *self.input.write() = Some(HookInput::start(session));
        true
    }

    pub fn read(&self) -> RwLockReadGuard<'_, Option<Arc<HookInput>>> {
        self.input.read()
    }

    pub fn connected(&self) -> bool {
        self.input
            .read()
            .as_ref()
            .is_some_and(|input| input.connected())
    }

    pub fn take(&self) -> Option<Arc<HookInput>> {
        self.input.write().take()
    }
}

pub struct HookInput {
    state: state::InputState,
    host: HostState,
    topology: topology::TopologyState,
    control: subscriber::ControlSender,
    connected: AtomicBool,
}

impl HookInput {
    pub fn start(session: &str) -> Arc<Self> {
        let (control, receiver) = subscriber::ControlSender::new();
        let value = Arc::new(Self {
            state: state::InputState::default(),
            host: HostState::default(),
            topology: topology::TopologyState::default(),
            control,
            connected: AtomicBool::new(false),
        });
        subscriber::Subscriber::spawn(format!("{session}-input"), value.clone(), receiver);
        value
    }

    pub fn topology(&self) -> TopologyGuard<'_> {
        self.topology.read()
    }

    pub fn mapped(&self, player: u8) -> Option<GamepadReport> {
        let state = self.raw(player)?;
        self.topology
            .map(player, &state.gamepad, &self.host.sample())
    }

    pub fn raw(&self, player: u8) -> Option<DeviceState> {
        if self.topology.read().keyboard_mouse(player) {
            Some(DeviceState::default())
        } else {
            self.state.get(player)
        }
    }

    pub fn resolved(&self, player: u8) -> Option<DeviceState> {
        let mut state = self.raw(player)?;
        let host = self.host.sample();
        state.pointer = self.topology.pointer(player, state.pointer, &host);
        state.sensor = self.topology.sensor(player, state.sensor);
        Some(state)
    }

    pub fn host(&self) -> &HostState {
        &self.host
    }

    pub fn connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }

    pub fn send_feedback(&self, player: u8, feedback: Feedback) -> bool {
        self.control.feedback(player, feedback)
    }

    pub(crate) fn receive(&self, event: polymer_ipc::input::InputMessage) {
        self.state.receive(event);
        self.host.receive(event);
    }

    pub(crate) fn set_topology(&self, value: polymer_controllers::topology::InputTopology) {
        self.topology.set(value);
    }

    pub(crate) fn set_connected(&self, connected: bool) {
        self.connected.store(connected, Ordering::Release);
    }
}
