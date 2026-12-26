//! Application-facing services used by the Polymer Deno extension.
//!
//! Domain policy lives here. The shell supplies only thread-affine platform
//! mechanics such as presentation, input routing, and window attachment.

mod achievements;
mod commands;
pub mod credentials;
mod device_commands;
pub mod emulator;
mod host;
pub mod input;
mod packages;
mod quickresume;
pub mod themes;
mod token_store;
pub use commands::{
    CredentialRecipients, EmulatorRecipients, FrontendCommands, FrontendRecipients,
    InputRecipients, ThemeRecipients,
};

use crate::ControllerProfiles;
use crate::{ConfigurationDefaults, LibraryService};
use parking_lot::RwLock;
use polymer_config::input::gamepad::StandardGamepad;
use polymer_deno::polymer::{
    ApiFuture, ConsoleStorage, InstanceToken, Library, PolymerHost, PolymerNotification,
    PolymerNotificationSender,
};
use polymer_input::{
    CalibrationCapture, DeviceId, InputEvent, InputHub, InputListener, ListenerHandle,
};
use polymer_library::StorageManager;
use serde_json::Value;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use token_store::TokenStore;

const CONTROLLER_API_RESPONSE_ATTEMPTS: usize = 3;
const CONTROLLER_API_RESPONSE_TIMEOUT: Duration = Duration::from_secs(5);
const CONTROLLER_CHANGE_RESPONSE_ATTEMPTS: usize =
    polymer_controllers::DEFAULT_CONTROLLER_TOPOLOGY_TRANSACTION_TIMEOUT.as_secs() as usize
        / CONTROLLER_API_RESPONSE_TIMEOUT.as_secs() as usize
        + 1;

#[derive(Clone)]
pub struct ControllerApiState {
    state: Arc<RwLock<Value>>,
    controller_profiles: ControllerProfiles,
    controller_assignments: Arc<RwLock<crate::ControllerAssignmentSnapshot>>,
}

impl Default for ControllerApiState {
    fn default() -> Self {
        Self {
            state: Arc::new(RwLock::new(serde_json::json!({
                "revision": 0,
                "controllers": {
                    "availability": {
                        "ble": "unknown",
                        "edr": "unknown",
                        "keyboardMouse": if cfg!(target_os = "android") { "unavailable" } else { "available" },
                    },
                    "bluetoothAdapters": [],
                    "devices": [],
                    "players": [
                        { "index": 0, "controller": null },
                        { "index": 1, "controller": null },
                        { "index": 2, "controller": null },
                        { "index": 3, "controller": null }
                    ],
                    "activeConnectionSession": null,
                    "layouts": []
                }
            }))),
            controller_profiles: ControllerProfiles::default(),
            controller_assignments: Arc::new(RwLock::new(Default::default())),
        }
    }
}

impl ControllerApiState {
    pub fn snapshot(&self) -> Value {
        self.state.read().clone()
    }

    pub fn controller_profiles(&self) -> ControllerProfiles {
        self.controller_profiles.clone()
    }

    pub(crate) fn controller_assignments(&self) -> crate::ControllerAssignmentSnapshot {
        self.controller_assignments.read().clone()
    }

    pub fn revision(&self) -> u64 {
        self.state.read()["revision"].as_u64().unwrap_or_default()
    }

    pub fn controllers(&self) -> Value {
        self.state.read()["controllers"].clone()
    }

    pub fn publish(&self, controllers: &Value, assignments: crate::ControllerAssignmentSnapshot) {
        let mut state = self.state.write();
        let published = &state["controllers"];
        let unchanged = controllers.as_object().is_some_and(|next| {
            next.iter()
                .all(|(key, value)| published.get(key) == Some(value))
        });
        if unchanged {
            return;
        }
        let mut controllers = controllers.clone();
        controllers["layouts"] =
            serde_json::to_value(polymer_controllers::layout::InputLayout::all())
                .unwrap_or_default();
        controllers["pad"] = serde_json::json!({
            "buttons": StandardGamepad::BUTTONS,
            "axes": StandardGamepad::axis_sources().collect::<Vec<_>>(),
        });
        *self.controller_assignments.write() = assignments;
        let revision = state["revision"]
            .as_u64()
            .unwrap_or_default()
            .wrapping_add(1);
        *state = serde_json::json!({
            "revision": revision,
            "controllers": controllers,
        });
    }
}

impl FrontendCommands {
    fn controller_api(&self, command: Value) -> ApiFuture<Result<Value, String>> {
        let client = self.clone();
        Box::pin(async move {
            let response_attempts =
                if command["type"] == polymer_controllers::CONTROLLER_SESSION_COMMIT_COMMAND {
                    // Live emulator reconfiguration can include several UIA
                    // operations. Give it enough time to reach the plugin's
                    // 60-second deadline plus one response interval.
                    CONTROLLER_CHANGE_RESPONSE_ATTEMPTS
                } else {
                    CONTROLLER_API_RESPONSE_ATTEMPTS
                };
            let mut response = client.request(
                |recipients| &recipients.input.controller_api,
                input::ControllerApi { command },
                "controller host is unavailable",
            );
            for attempt in 1..=response_attempts {
                match tokio::time::timeout(CONTROLLER_API_RESPONSE_TIMEOUT, &mut response).await {
                    Ok(result) => {
                        return result;
                    }
                    Err(_) if attempt < response_attempts => {
                        tracing::warn!(
                            attempt,
                            "controller API response is delayed; continuing to wait"
                        );
                    }
                    Err(_) => return Err("controller API command timed out".to_owned()),
                }
            }
            unreachable!("controller API response attempts are nonzero")
        })
    }
}
/// Runtime-owned implementation of all non-DOM `Polymer.*` services.
pub struct FrontendServices {
    plugins: Arc<polymer_pluginhost::runtime::PluginRuntime>,
    packages: polymer_pluginhost::packages::PackageManager,
    configuration: Option<ConfigurationDefaults>,
    library: Option<LibraryService>,
    launchable_configurations:
        Option<Arc<crate::launchable_configuration::LaunchableConfigurations>>,
    storage: Option<Arc<StorageManager>>,
    storage_service: Result<crate::StorageService, String>,
    job_service: Result<crate::JobService, String>,
    prepared_filesystems: TokenStore<polymer_vfs::PreparedFilesystemLaunch>,
    controller_sessions: TokenStore<polymer_pluginhost::controller::ControllerSession>,
    achievements: TokenStore<achievements::PreparedAchievements>,
    /// The launchable of each launch, for the events published to service plugins.
    launches: dashmap::DashMap<u32, Option<String>>,
    played: dashmap::DashMap<u32, u64>,
    input_sources: InputHub,
    controller_api: ControllerApiState,
    commands: FrontendCommands,
    notifications: PolymerNotificationSender,
    deno_input: Arc<DenoInputListener>,
    input_listener: ListenerHandle,
    calibration_captures: dashmap::DashMap<DeviceId, CalibrationCapture>,
    shaders: polymer_library::ShaderLibrary,
}

struct DenoInputListener {
    hub: InputHub,
    notifications: PolymerNotificationSender,
    dirty: [AtomicBool; 8],
}

impl DenoInputListener {
    fn new(hub: InputHub, notifications: PolymerNotificationSender) -> Self {
        Self {
            hub,
            notifications,
            dirty: std::array::from_fn(|_| AtomicBool::new(false)),
        }
    }

    /// Rearms a player's notification once script has received it, whether
    /// or not anything reads the state: a notification that arrives before a
    /// theme listens, or while a grip/order session has unassigned the
    /// player, must not suppress every later one. A state change after this
    /// queues a fresh notification, so no change goes unreported.
    fn delivered(&self, index: u8) {
        if let Some(dirty) = self.dirty.get(usize::from(index)) {
            dirty.store(false, Ordering::Release);
        }
    }

    fn get(&self, index: u8) -> Option<Value> {
        let index = polymer_input::PlayerIndex::new(index);
        let state = self.hub.state(index)?;
        Some(serde_json::json!({
            "buttons": state.gamepad.buttons, "leftStick": state.gamepad.left_stick,
            "rightStick": state.gamepad.right_stick, "leftTrigger": state.gamepad.left_trigger,
            "rightTrigger": state.gamepad.right_trigger, "accelerometer": state.sensor.accelerometer,
            "gyroscope": state.sensor.gyroscope, "orientation": state.sensor.has_orientation.then_some(state.sensor.orientation),
            "pointer": { "position": state.pointer.position, "delta": state.pointer.delta, "flags": state.pointer.flags.bits(), "kind": format!("{:?}", state.pointer.kind) },
            "battery": { "level": state.battery.level, "charging": state.battery.charging }
        }))
    }
}

impl InputListener for DenoInputListener {
    fn on_input(&self, event: InputEvent<'_>) {
        use polymer_deno::polymer::PolymerNotification;
        let InputEvent::State { index, .. } = event else {
            return;
        };
        if self.dirty[usize::from(index.get())].swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = self
            .notifications
            .send(PolymerNotification::InputChanged { index: index.get() });
    }
}

impl FrontendServices {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        plugins: Arc<polymer_pluginhost::runtime::PluginRuntime>,
        configuration: Option<ConfigurationDefaults>,
        library: Option<LibraryService>,
        local_storage: Option<polymer_deno::webstorage::LocalStorage>,
        input_sources: InputHub,
        controller_api: ControllerApiState,
        commands: FrontendCommands,
        notifications: PolymerNotificationSender,
        shaders: polymer_library::ShaderLibrary,
    ) -> Self {
        let deno_input = Arc::new(DenoInputListener::new(
            input_sources.clone(),
            notifications.clone(),
        ));
        let input_listener = input_sources.add_listener(deno_input.clone());
        if let Some(library) = &library {
            Self::forward_broadcast(
                library.subscribe_sources(),
                notifications.clone(),
                PolymerNotification::LibrarySourcesChanged,
            );
            Self::forward_broadcast(
                library.subscribe(),
                notifications.clone(),
                |event| match event {
                    polymer_scraping::ScrapingEvent::LibraryContentChanged { root_binary_id } => {
                        PolymerNotification::LibraryContentChanged {
                            root_binary_id: root_binary_id.simple().to_string(),
                        }
                    }
                    polymer_scraping::ScrapingEvent::LibraryMetadataChanged {
                        root_binary_id,
                        keys,
                    } => PolymerNotification::LibraryMetadataChanged {
                        root_binary_id: root_binary_id.simple().to_string(),
                        keys,
                    },
                },
            );
        }
        let mut plugin_events = polymer_pluginhost::runtime::PluginEvent::subscribe();
        let plugin_notifications = notifications.clone();
        tokio::spawn(async move {
            loop {
                let event = tokio::select! {
                    _ = plugin_notifications.closed() => break,
                    event = plugin_events.recv() => match event {
                        Some(event) => event,
                        None => break,
                    },
                };
                let notification = PolymerNotification::PluginEvent(
                    serde_json::to_value(event).expect("plugin events are JSON-compatible"),
                );
                if plugin_notifications.send(notification).is_err() {
                    break;
                }
            }
        });
        Self::watch_credentials(plugins.handle(), notifications.clone());
        let packages = plugins.handle().packages();
        Self::forward_broadcast(packages.subscribe(), notifications.clone(), |()| {
            PolymerNotification::PluginPackagesChanged
        });
        let (updating, shell) = (packages.clone(), notifications.clone());
        tokio::spawn(async move {
            tokio::select! {
                () = shell.closed() => {}
                () = updating.keep_updated() => {}
            }
        });
        plugins
            .handle()
            .load::<dyn polymer_pluginhost::emulator::EmulatorPluginInstance>();
        plugins
            .handle()
            .load::<dyn polymer_pluginhost::platform::PlatformPluginInstance>();
        let launchable_configurations =
            library
                .as_ref()
                .zip(local_storage)
                .map(|(library, storage)| {
                    Arc::new(
                        crate::launchable_configuration::LaunchableConfigurations::new(
                            library.catalog(),
                            storage,
                            plugins.handle(),
                            library.configuration_locks(),
                        ),
                    )
                });
        let storage = polymer_library::StorageManager::shared().ok();
        let storage_service = crate::StorageService::start(
            storage.clone(),
            plugins.handle(),
            library.as_ref().map(LibraryService::catalog),
        )
        .map_err(|error| format!("could not start storage actor: {error}"));
        let jobs = plugins.handle().jobs().cloned();
        if let Some(jobs) = &jobs {
            Self::forward_broadcast(jobs.subscribe(), notifications.clone(), |job| {
                PolymerNotification::JobChanged(
                    serde_json::to_value(job).expect("jobs are serializable"),
                )
            });
        }
        let job_service = crate::JobService::start(
            jobs,
            storage_service.as_ref().ok().cloned(),
            library.as_ref().map(LibraryService::client),
            library.as_ref().map(LibraryService::catalog),
        )
        .map_err(|error| format!("could not start jobs actor: {error}"));
        Self {
            packages,
            plugins,
            configuration,
            library,
            launchable_configurations,
            storage,
            storage_service,
            job_service,
            prepared_filesystems: TokenStore::default(),
            controller_sessions: TokenStore::default(),
            achievements: TokenStore::default(),
            launches: dashmap::DashMap::new(),
            played: dashmap::DashMap::new(),
            input_sources,
            controller_api,
            commands,
            notifications,
            deno_input,
            input_listener,
            calibration_captures: dashmap::DashMap::new(),
            shaders,
        }
    }
}

impl FrontendServices {
    fn forward_broadcast<T: Clone + Send + 'static>(
        mut events: tokio::sync::broadcast::Receiver<T>,
        notifications: PolymerNotificationSender,
        notification: impl Fn(T) -> PolymerNotification + Send + 'static,
    ) {
        tokio::spawn(async move {
            loop {
                let event = match events.recv().await {
                    Ok(event) => event,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                };
                if notifications.send(notification(event)).is_err() {
                    break;
                }
            }
        });
    }

    fn watch_credentials(
        handle: polymer_pluginhost::runtime::PluginRuntimeHandle,
        notifications: PolymerNotificationSender,
    ) {
        let mut changes = handle.subscribe_credentials();
        tokio::spawn(async move {
            if let Err(error) = handle.load_credentials().await {
                tracing::warn!(%error, "could not load credentials");
            }
            let _ = notifications.send(PolymerNotification::CredentialsChanged);
            loop {
                tokio::select! {
                    _ = notifications.closed() => break,
                    change = changes.recv() => match change {
                        Ok(()) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    },
                }
                if notifications
                    .send(PolymerNotification::CredentialsChanged)
                    .is_err()
                {
                    break;
                }
            }
        });
    }

    async fn run_login(
        handle: polymer_pluginhost::runtime::PluginRuntimeHandle,
        id: String,
        mut window: credentials::LoginWindow,
    ) -> Result<(), String> {
        let mut captured = None;
        while let Some(event) = window.events.recv().await {
            match event {
                credentials::LoginEvent::Captured(fields) => captured = Some(fields),
                credentials::LoginEvent::Loaded => {
                    let Some(fields) = captured.take() else {
                        continue;
                    };
                    match handle
                        .authenticate(
                            &id,
                            fields,
                            window.session.clone(),
                            handle.cancellation_token(),
                        )
                        .await
                    {
                        Ok(()) => {
                            (window.close)();
                            return Ok(());
                        }
                        Err(error) if error.code == "CREDENTIAL_STORE_FAILED" => {
                            (window.close)();
                            return Err(error.message);
                        }
                        Err(error) => {
                            tracing::info!(credential = %id, error = %error.message, "login was not accepted");
                        }
                    }
                }
                credentials::LoginEvent::Closed => break,
            }
        }
        Err("the login window was closed before logging in".to_owned())
    }
}

impl FrontendServices {
    fn record_play(
        &self,
        launch: u32,
        name: &str,
        launchable: Option<&str>,
        at: u64,
        payload: &Value,
    ) {
        let (Some(library), Some(launchable)) = (
            &self.library,
            launchable.and_then(|id| uuid::Uuid::parse_str(id).ok()),
        ) else {
            return;
        };
        let event = match name {
            "launch.ready" => {
                self.played.insert(launch, at);
                polymer_library::PlayEvent::Started { at: at as f64 }
            }
            "launch.closed" => match self.played.remove(&launch) {
                Some((_, started)) => polymer_library::PlayEvent::Stopped {
                    seconds: at.saturating_sub(started) as f64 / 1000.0,
                },
                None => return,
            },
            "launch.suspend" => polymer_library::PlayEvent::Suspended {
                emulator: payload["emulator"].as_str().unwrap_or_default().to_owned(),
                version: payload["version"].as_str().unwrap_or_default().to_owned(),
            },
            "launch.resume" => polymer_library::PlayEvent::Resumed,
            _ => return,
        };
        library.record_play(launchable, event);
    }
}
