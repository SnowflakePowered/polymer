mod host;
pub mod script;
mod state;
mod subscriber;
mod topology;

pub use host::HostState;
pub use topology::TopologyGuard;

use parking_lot::{Condvar, Mutex, RwLock, RwLockReadGuard};
use polymer_protocol::input::{Capabilities, DeviceState, Feedback, GamepadReport};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub struct HookInputSlot {
    started: AtomicBool,
    input: Arc<RwLock<Option<Arc<HookInput>>>>,
}

impl HookInputSlot {
    pub fn start_worker<T: Send + Sync + 'static>(
        &self,
        session: &str,
        name: &str,
        owner: &Arc<T>,
        drain: fn(&T),
    ) {
        if self.start(session) {
            self.watch_changes(name, owner, drain);
        }
    }

    pub fn watch_changes<T: Send + Sync + 'static>(
        &self,
        name: &str,
        owner: &Arc<T>,
        drain: fn(&T),
    ) {
        let Some(input) = self.read().clone() else {
            return;
        };
        let slot = self.input.clone();
        let owner = Arc::downgrade(owner);
        let _ = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let mut seen = 0;
                loop {
                    seen = input.wait_change(seen);
                    if slot.read().is_none() {
                        break;
                    }
                    let Some(owner) = owner.upgrade() else { break };
                    drain(&owner);
                }
            });
    }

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
        let input = self.input.write().take()?;
        input.change();
        Some(input)
    }
}

impl Drop for HookInputSlot {
    fn drop(&mut self) {
        self.take();
    }
}

pub struct HookInput {
    state: state::InputState,
    host: HostState,
    topology: topology::TopologyState,
    control: subscriber::ControlSender,
    connected: AtomicBool,
    /// How many times the input or its topology changed.
    changes: Mutex<u64>,
    changed: Condvar,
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
            changes: Mutex::new(0),
            changed: Condvar::new(),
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

    /// Blocks until the input changes after `seen`, a count this returned before, and returns the new count.
    pub fn wait_change(&self, seen: u64) -> u64 {
        let mut changes = self.changes.lock();
        while *changes == seen {
            self.changed.wait(&mut changes);
        }
        *changes
    }

    fn change(&self) {
        *self.changes.lock() += 1;
        self.changed.notify_all();
    }

    pub fn capabilities(&self, player: u8) -> Capabilities {
        self.state
            .capabilities
            .get(usize::from(player))
            .map(|capabilities| *capabilities.read())
            .unwrap_or_default()
    }

    pub fn send_feedback(&self, player: u8, feedback: Feedback) -> bool {
        self.control.feedback(player, feedback)
    }

    pub(crate) fn receive(&self, event: polymer_ipc::input::InputMessage) {
        self.state.receive(event);
        self.host.receive(event);
        self.change();
    }

    pub(crate) fn set_topology(&self, value: polymer_controllers::topology::InputTopology) {
        self.topology.set(value);
        self.change();
    }

    pub(crate) fn set_connected(&self, connected: bool) {
        self.connected.store(connected, Ordering::Release);
        self.change();
    }
}
