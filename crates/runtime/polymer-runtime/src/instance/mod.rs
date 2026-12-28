use crate::Hooks;
use crossfire::mpmc;
use parking_lot::Mutex;
use polymer_ipc::input::host::InputIpcListener;
pub use polymer_platform::{AudioState, HotkeyChord, NormalizedVolume};
use polymer_platform::{Guest, GuestInput, ProcessExitReceiver};
use polymer_surface::{
    ConsumerPreference, SurfaceEventReceiver, SurfaceInputSink, SurfaceManager, SurfaceSource,
    TrackedSurfaceConfig, TrackedSurfaceHandle, TrackedSurfaceId,
};
use std::{
    collections::HashSet,
    fmt, io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};
use watchable::Watchable;

mod config;

pub use config::*;

struct GuestSlot(Mutex<Option<Box<dyn Guest>>>);

impl SurfaceInputSink for GuestSlot {
    fn send_input(&self, input: GuestInput) -> io::Result<()> {
        let guard = self.0.lock();
        let guest = guard
            .as_ref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "guest unavailable"))?;
        guest.send_input(input)
    }
}

#[derive(Clone)]
pub struct EmulatorActionEndpoint {
    lifecycle: Arc<InstanceLifecycle>,
}

impl EmulatorActionEndpoint {
    pub fn activate_keyboard(&self, code: &str, modifiers: &[String]) -> Result<(), String> {
        let surface = self
            .lifecycle
            .surfaces
            .primary_handle()
            .ok_or_else(|| "emulator action has no active target surface".to_owned())?;
        surface
            .send_hotkey(&HotkeyChord {
                modifiers: modifiers.to_vec(),
                key: code.to_owned(),
            })
            .map_err(|error| error.to_string())
    }

    pub fn activate_bindings(&self, player: u8, keys: &[String]) -> Result<(), String> {
        let mut buttons = 0u32;
        for key in keys {
            let key = key
                .parse::<consolespec::input::BindingKey>()
                .map_err(|error| error.to_string())?;
            let Some(polymer_controllers::model::Control::Button(button)) =
                polymer_controllers::model::Control::from_key(key)
            else {
                return Err(format!("action binding '{key}' is not a gamepad button"));
            };
            buttons |= 1 << button;
        }
        self.lifecycle
            .input
            .activate_buttons(polymer_input::PlayerIndex::new(player), buttons)
    }
}

pub struct EmulatorInstance {
    process_id: u32,
    lifecycle: Arc<InstanceLifecycle>,
    events: SurfaceEventReceiver,
}

impl SurfaceSource for EmulatorInstance {
    fn subscribe_surfaces(&self) -> SurfaceEventReceiver {
        self.events.clone()
    }
}

impl EmulatorInstance {
    pub fn launch(
        config: EmulatorLaunchConfig,
        filesystem: &polymer_vfs::MountedFilesystem,
    ) -> Result<Self, LaunchError> {
        Self::launch_with_waker(config, filesystem, || {})
    }

    pub fn launch_with_waker(
        config: EmulatorLaunchConfig,
        filesystem: &polymer_vfs::MountedFilesystem,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, LaunchError> {
        Self::launch_with_input(config, filesystem, wake, |_| Ok(()))
    }

    pub fn launch_with_input(
        config: EmulatorLaunchConfig,
        filesystem: &polymer_vfs::MountedFilesystem,
        wake: impl Fn() + Send + Sync + 'static,
        configure_input: impl FnOnce(InputIpcListener) -> Result<(), String>,
    ) -> Result<Self, LaunchError> {
        config.validate()?;
        let request = config.guest_request(filesystem)?;
        let guest = Arc::new(GuestSlot(Mutex::new(None)));
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let input = InputIpcListener::bind(&config.session)?;
        if let Err(error) = configure_input(input.clone()) {
            input.shutdown();
            return Err(LaunchError::InvalidConfig(error));
        }
        let (event_sender, event_receiver) = mpmc::unbounded_blocking();
        let sink: Arc<dyn SurfaceInputSink> = guest.clone();
        let surfaces = Arc::new(SurfaceManager::new(
            &config.hooks.graphics,
            config.tracked_surfaces.clone(),
            config.skip_surfaces,
            Arc::downgrade(&sink),
            event_sender,
        ));
        if let Err(error) = surfaces.start_capture(&config.session, config.consumer, Some(wake)) {
            input.shutdown();
            return Err(error.into());
        }
        let mut process =
            match crate::launch::GuestPlatform::launch(&request, filesystem, input.clone()) {
                Ok(process) => process,
                Err(error) => {
                    surfaces.shutdown();
                    input.shutdown();
                    return Err(error.into());
                }
            };
        let process_id = process.id().0;
        let wait_handle = match process.subscribe_exit() {
            Ok(wait_handle) => wait_handle,
            Err(error) => {
                let _ = process.terminate_tree_and_wait();
                surfaces.shutdown();
                input.shutdown();
                return Err(error.into());
            }
        };
        *guest.0.lock() = Some(process);
        let state = Watchable::new(InstanceState::Starting);
        let lifecycle = Arc::new(InstanceLifecycle {
            guest,
            input: input.clone(),
            state: state.clone(),
            surfaces: surfaces.clone(),
            finishing: AtomicBool::new(false),
            monitor: Mutex::new(None),
            wake_guest: std::sync::OnceLock::new(),
        });
        state.replace(InstanceState::Running);
        if let Err(error) = lifecycle.start_monitor(wait_handle) {
            lifecycle.finish(InstanceExit::Terminated);
            return Err(error.into());
        }
        Ok(Self {
            process_id,
            lifecycle,
            events: event_receiver,
        })
    }

    pub const fn process_id(&self) -> u32 {
        self.process_id
    }

    pub fn state(&self) -> InstanceState {
        self.lifecycle.state.get()
    }

    pub fn input(&self) -> InputIpcListener {
        self.lifecycle.input.clone()
    }

    pub fn on_guest_change(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        if let Some(guest) = self.lifecycle.guest.0.lock().as_mut() {
            guest.on_audio_change(wake.clone());
        }
        self.lifecycle.input.on_guest_message(wake.clone());
        let _ = self.lifecycle.wake_guest.set(wake.clone());
        polymer_pluginhost::channel::ChannelRequests::on_request(Arc::downgrade(&wake));
        wake();
    }

    pub fn action_endpoint(&self) -> EmulatorActionEndpoint {
        EmulatorActionEndpoint {
            lifecycle: self.lifecycle.clone(),
        }
    }

    pub fn tracked_surface(&self, id: TrackedSurfaceId) -> Option<TrackedSurfaceHandle> {
        self.lifecycle.surfaces.active_handle(id)
    }

    pub fn tracked_surfaces(&self) -> Vec<TrackedSurfaceHandle> {
        self.lifecycle.surfaces.active_handles()
    }

    pub fn subscribe_surfaces(&self) -> SurfaceEventReceiver {
        self.events.clone()
    }

    pub fn audio_state(&self) -> AudioState {
        self.lifecycle
            .guest
            .0
            .lock()
            .as_ref()
            .and_then(|guest| guest.audio_state().ok())
            .unwrap_or_default()
    }

    pub fn set_volume(&self, volume: NormalizedVolume) {
        if let Some(guest) = self.lifecycle.guest.0.lock().as_ref()
            && let Err(error) = guest.set_volume(volume)
        {
            tracing::warn!("polymer: setting guest volume failed: {error}");
        }
    }

    pub fn set_muted(&self, muted: bool) {
        if let Some(guest) = self.lifecycle.guest.0.lock().as_ref()
            && let Err(error) = guest.set_muted(muted)
        {
            tracing::warn!("polymer: setting guest mute failed: {error}");
        }
    }

    pub fn close(&mut self) -> InstanceExit {
        self.lifecycle.finish(InstanceExit::Terminated);
        let exit = self.lifecycle.wait_blocking();
        self.lifecycle.join_monitor();
        exit
    }

    pub async fn wait(&mut self) -> InstanceExit {
        let states = self.lifecycle.state.watch();
        states.mark_read();
        loop {
            if let Some(exit) = terminal_exit(&self.lifecycle.state) {
                self.lifecycle.join_monitor();
                return exit;
            }
            if states.next_value_async().await.is_err() {
                let exit = terminal_exit(&self.lifecycle.state).unwrap_or(InstanceExit::Natural);
                self.lifecycle.join_monitor();
                return exit;
            }
        }
    }
}

impl Drop for EmulatorInstance {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

fn terminal_exit(state: &Watchable<InstanceState>) -> Option<InstanceExit> {
    match state.get() {
        InstanceState::Exited(exit) => Some(exit.clone()),
        _ => None,
    }
}

struct InstanceLifecycle {
    guest: Arc<GuestSlot>,
    input: InputIpcListener,
    state: Watchable<InstanceState>,
    surfaces: Arc<SurfaceManager>,
    finishing: AtomicBool,
    monitor: Mutex<Option<JoinHandle<()>>>,
    wake_guest: std::sync::OnceLock<Arc<dyn Fn() + Send + Sync>>,
}

impl InstanceLifecycle {
    fn start_monitor(self: &Arc<Self>, wait: ProcessExitReceiver) -> io::Result<()> {
        let lifecycle = Arc::downgrade(self);
        let worker = thread::Builder::new()
            .name("polymer-process-wait".to_owned())
            .spawn(move || {
                let exit = match wait.recv() {
                    Ok(Ok(exit)) => {
                        tracing::info!(?exit, "polymer: emulator process exited");
                        InstanceExit::Natural
                    }
                    Ok(Err(error)) => InstanceExit::Failed(Arc::from(error.to_string())),
                    Err(error) => InstanceExit::Failed(Arc::from(error.to_string())),
                };
                if let Some(lifecycle) = lifecycle.upgrade() {
                    lifecycle.finish(exit);
                }
            })?;
        *self.monitor.lock() = Some(worker);
        Ok(())
    }

    fn finish(&self, exit: InstanceExit) {
        if self.finishing.swap(true, Ordering::AcqRel) {
            return;
        }
        self.state.replace(InstanceState::Closing);
        let process = self.guest.0.lock().take();
        if let Some(mut process) = process {
            let _ = process.terminate_tree_and_wait();
        }
        self.surfaces.shutdown();
        self.input.shutdown();
        self.state.replace(InstanceState::Exited(exit));
        if let Some(wake) = self.wake_guest.get() {
            wake();
        }
        self.state.shutdown();
    }

    fn wait_blocking(&self) -> InstanceExit {
        let watcher = self.state.watch();
        watcher.mark_read();
        loop {
            if let Some(exit) = terminal_exit(&self.state) {
                return exit;
            }
            if watcher.next_value().is_err() {
                return terminal_exit(&self.state).unwrap_or(InstanceExit::Natural);
            }
        }
    }

    fn join_monitor(&self) {
        if let Some(worker) = self.monitor.lock().take() {
            let _ = worker.join();
        }
    }
}

impl Drop for InstanceLifecycle {
    fn drop(&mut self) {
        self.finish(InstanceExit::Terminated);
        self.join_monitor();
    }
}
