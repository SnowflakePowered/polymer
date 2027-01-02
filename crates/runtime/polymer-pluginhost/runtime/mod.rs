pub(crate) mod events;
pub(crate) mod jobs;
mod platform;
mod platforms;
mod updates;
pub use events::{EventEmitter, PluginEvent};
pub use platform::UpdateTarget;
pub use polymer_pluginmanifest::ServiceEventName;
pub use service_session::{ServiceEvent, ServicePluginInstance};
pub(crate) mod controller_session;
mod credentials;
mod invocation;
pub(crate) mod js;
mod options;
mod retained;
mod service_session;
mod worker;

pub(crate) use invocation::InvocationControl;
pub use invocation::{
    PluginCancellationToken, PluginInvocationError, PluginInvocationResult, PluginRuntimeOptions,
};

use crate::{
    controller::ControllerSession,
    emulator::{
        EmulatorLaunchArguments, EmulatorLaunchInvocation, EmulatorPluginInstance, QuickResumeData,
    },
    filesystem::StorageFactories,
    loading::PluginRegistry,
    plugin::PluginInstance,
    scraper::{ScrapeInput, ScrapeResult, ScraperPluginInstance},
};
use controller_session::ControllerActor;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
use tokio::sync::{OnceCell, Semaphore};
use worker::{
    WorkerOptions, invoke_export, invoke_optional_export, invoke_scrape_generator, plugin_exports,
    run_worker,
};

struct RuntimeState {
    packages: crate::packages::PackageManager,
    registry: PluginRegistry,
    directories: polymer_library::Directories,
    permits: Arc<Semaphore>,
    next_call: AtomicU64,
    active: dashmap::DashMap<u64, Arc<InvocationControl>>,
    plugins: dashmap::DashMap<Box<str>, Arc<PluginLifecycle>>,
    shutdown: AtomicBool,
    jobs: Option<Arc<polymer_library::jobs::JobStore>>,
    credentials: Arc<crate::credentials::CredentialState>,
    library: crate::library::LibraryBinding,
    services: dashmap::DashMap<Box<str>, service_session::ServiceQueue>,
}

struct PluginLifecycle {
    plugin: Arc<dyn PluginInstance>,
    events: Arc<events::EventEmitter>,
    jobs: jobs::PluginJobs,
    storage: Arc<crate::plugin_storage::PluginStorage>,
    /// The functions the plugin exports, discovered when it first loads in this process.
    loaded: OnceCell<Arc<BTreeSet<String>>>,
    /// Whether the plugin's contents are usable: false when `onPluginLoad` returned false,
    /// until a content refresh succeeds.
    ready: AtomicBool,
    /// Serializes the plugin's bootstraps.
    bootstrap: Arc<tokio::sync::Mutex<()>>,
}

impl PluginLifecycle {
    fn new(
        plugin: Arc<dyn PluginInstance>,
        store: Option<Arc<polymer_library::jobs::JobStore>>,
    ) -> Self {
        Self {
            events: Arc::new(events::EventEmitter::new(plugin.id())),
            jobs: jobs::PluginJobs {
                store,
                plugin: plugin.id().to_owned(),
            },
            plugin,
            storage: Arc::new(crate::plugin_storage::PluginStorage::default()),
            loaded: OnceCell::new(),
            ready: AtomicBool::new(true),
            bootstrap: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    async fn load(
        &self,
        runtime: &mut polymer_deno::Runtime,
        entrypoint: &str,
    ) -> Result<(), PluginInvocationError> {
        runtime
            .js_runtime_mut()
            .op_state()
            .borrow_mut()
            .put(self.events.clone());
        let state = runtime.js_runtime_mut().op_state();
        state.borrow_mut().put(self.jobs.clone());
        self.loaded
            .get_or_try_init(|| async {
                let result = invoke_optional_export(
                    runtime.js_runtime_mut(),
                    entrypoint,
                    "onPluginLoad",
                    Vec::new(),
                )
                .await;
                match &result {
                    Ok(value) => self.ready.store(
                        !matches!(value, Some(Value::Bool(false))),
                        Ordering::Release,
                    ),
                    Err(_) => self.storage.clear(),
                }
                result?;
                let exports = plugin_exports(runtime.js_runtime_mut(), entrypoint).await?;
                Ok::<_, PluginInvocationError>(Arc::new(exports))
            })
            .await
            .map(|_| ())
    }
}

pub enum ExportInvocation {
    EmulatorLaunch { explicit_default: bool },
    Generic,
}

impl ExportInvocation {
    pub fn is_emulator_launch(path: &[String]) -> bool {
        matches!(path, [name] if name == "onLaunch")
            || matches!(path, [root, name] if root == "default" && name == "onLaunch")
    }

    fn parse(path: &[String]) -> Result<Self, PluginInvocationError> {
        if path.is_empty() || path.iter().any(String::is_empty) {
            return Err(PluginInvocationError::new(
                "TypeError",
                "INVALID_EXPORT_PATH",
                "plugin export path must contain non-empty property names",
            ));
        }
        Ok(if Self::is_emulator_launch(path) {
            Self::EmulatorLaunch {
                explicit_default: path.len() == 2,
            }
        } else {
            Self::Generic
        })
    }
}

impl EmulatorLaunchInvocation {
    fn prepare(
        plugin: Arc<dyn EmulatorPluginInstance>,
        arguments: Vec<Value>,
        storage: StorageFactories,
        quick_resume: Option<QuickResumeData>,
        explicit_default: bool,
    ) -> Result<Self, PluginInvocationError> {
        let [mut arguments]: [Value; 1] = arguments.try_into().map_err(|_| {
            PluginInvocationError::new(
                "TypeError",
                "INVALID_ARGUMENTS",
                "onLaunch expects exactly one argument object",
            )
        })?;
        let object = arguments.as_object_mut().ok_or_else(|| {
            PluginInvocationError::new(
                "TypeError",
                "INVALID_ARGUMENTS",
                "onLaunch expects exactly one argument object",
            )
        })?;
        let console = object
            .get("console")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                PluginInvocationError::new(
                    "TypeError",
                    "INVALID_ARGUMENTS",
                    "onLaunch arguments require a string console",
                )
            })?
            .to_owned();
        let topology = serde_json::from_value::<polymer_controllers::ControllerTopology>(
            object.get("controllerTopology").cloned().ok_or_else(|| {
                PluginInvocationError::new(
                    "TypeError",
                    "INVALID_ARGUMENTS",
                    "onLaunch arguments require controllerTopology",
                )
            })?,
        )
        .map_err(|error| {
            PluginInvocationError::new(
                "TypeError",
                "INVALID_ARGUMENTS",
                format!("invalid onLaunch controllerTopology: {error}"),
            )
        })?;
        let assignments = topology
            .port_assignments()
            .map_err(PluginInvocationError::worker)?;
        let configuration = plugin
            .materialize(&console, assignments)
            .map_err(PluginInvocationError::worker)?;
        object.remove("storage");
        Ok(Self {
            plugin,
            arguments,
            configuration,
            storage,
            quick_resume,
            topology,
            explicit_default,
        })
    }
}

#[derive(Default)]
pub struct InvokeOptions {
    pub storage: StorageFactories,
    pub quick_resume: Option<QuickResumeData>,
    pub cancellation: Option<PluginCancellationToken>,
}

/// Owns plugin scheduling and application-shutdown cancellation.
pub struct PluginRuntime {
    handle: PluginRuntimeHandle,
}

impl PluginRuntime {
    pub fn new(
        registry: PluginRegistry,
        directories: polymer_library::Directories,
        options: PluginRuntimeOptions,
    ) -> Self {
        assert!(
            options.max_concurrent_calls > 0,
            "plugin runtime must allow at least one active call"
        );
        let credentials = options.credentials.unwrap_or_else(|| {
            Arc::new(crate::credentials::CredentialState::new(
                directories.credentials(),
            ))
        });
        Self {
            handle: PluginRuntimeHandle {
                state: Arc::new(RuntimeState {
                    packages: crate::packages::PackageManager::new(&directories, registry.clone()),
                    registry,
                    directories,
                    permits: Arc::new(Semaphore::new(options.max_concurrent_calls)),
                    next_call: AtomicU64::new(1),
                    active: dashmap::DashMap::new(),
                    plugins: dashmap::DashMap::new(),
                    shutdown: AtomicBool::new(false),
                    jobs: options.jobs,
                    credentials,
                    library: crate::library::LibraryBinding(options.library),
                    services: dashmap::DashMap::new(),
                }),
            },
        }
    }

    pub fn handle(&self) -> PluginRuntimeHandle {
        self.handle.clone()
    }
}

impl Drop for PluginRuntime {
    fn drop(&mut self) {
        self.handle.state.shutdown.store(true, Ordering::Release);
        self.handle.cancel_all();
        self.handle.state.services.clear();
        self.handle.state.permits.close();
    }
}

/// Cloneable entry point used by native coordinators and Deno op adapters.
#[derive(Clone)]
pub struct PluginRuntimeHandle {
    state: Arc<RuntimeState>,
}

impl PluginRuntimeHandle {
    pub fn registry(&self) -> &PluginRegistry {
        &self.state.registry
    }

    fn instance(&self, plugin_id: &str) -> Result<Arc<dyn PluginInstance>, PluginInvocationError> {
        self.registry()
            .plugin::<dyn PluginInstance>(plugin_id)
            .ok_or_else(|| {
                PluginInvocationError::new(
                    "NotFoundError",
                    "UNKNOWN_PLUGIN",
                    format!("unknown plugin '{plugin_id}'"),
                )
            })
    }

    /// What a fresh worker for the plugin needs, including the user's choices for its options.
    async fn worker_options(
        &self,
        plugin: &dyn PluginInstance,
        storage: StorageFactories,
        quick_resume: Option<QuickResumeData>,
    ) -> Result<WorkerOptions, PluginInvocationError> {
        let mut options = WorkerOptions::for_plugin(
            plugin,
            self.directories(),
            storage,
            quick_resume,
            &self.saved_config(plugin.id()).await,
            self.registry().jsr_overrides(),
            self.credentials_binding(plugin).await,
        )
        .map_err(PluginInvocationError::worker)?;
        options.library = self.state.library.clone();
        Ok(options)
    }

    pub fn jobs(&self) -> Option<&Arc<polymer_library::jobs::JobStore>> {
        self.state.jobs.as_ref()
    }

    /// Installs, updates and removes the plugins in this runtime's registry.
    pub fn packages(&self) -> crate::packages::PackageManager {
        self.state.packages.clone().with_runtime(self.clone())
    }

    pub fn cancellation_token(&self) -> PluginCancellationToken {
        PluginCancellationToken {
            control: Arc::new(InvocationControl::new()),
        }
    }

    /// Run `onPluginLoad` for every plugin implementing `I` now instead of on its first
    /// invocation. Loads run in the background; failures are reported as load progress.
    pub fn load<I>(&self)
    where
        I: PluginInstance + ?Sized,
        Arc<I>: std::any::Any + Send + Sync,
    {
        for plugin in self.registry().plugins::<I>() {
            let handle = self.clone();
            let id = plugin.id().to_owned();
            tokio::spawn(async move {
                if let Err(error) = handle.exports(&id).await {
                    tracing::warn!(plugin = %id, %error, "plugin failed to load");
                }
            });
        }
    }

    pub async fn exports(
        &self,
        plugin_id: &str,
    ) -> Result<BTreeSet<String>, PluginInvocationError> {
        let plugin = self.instance(plugin_id)?;
        let lifecycle = self.lifecycle(plugin.clone());
        if let Some(exports) = lifecycle.loaded.get() {
            return Ok(exports.as_ref().clone());
        }
        let worker = self
            .worker_options(plugin.as_ref(), Default::default(), None)
            .await?;
        self.run_plugin_worker(
            plugin.clone(),
            worker,
            self.cancellation_token(),
            async |_, _| Ok(()),
        )
        .await?;
        Ok(lifecycle
            .loaded
            .get()
            .map(|e| e.as_ref().clone())
            .unwrap_or_default())
    }

    /// The state shared by the calls to one loaded version of a plugin. A plugin that replaced
    /// another starts over.
    fn lifecycle(&self, plugin: Arc<dyn PluginInstance>) -> Arc<PluginLifecycle> {
        let create = || {
            Arc::new(PluginLifecycle::new(
                plugin.clone(),
                self.state.jobs.clone(),
            ))
        };
        let mut lifecycle = self
            .state
            .plugins
            .entry(plugin.id().into())
            .or_insert_with(create);
        if Arc::ptr_eq(&lifecycle.plugin, &plugin) {
            return lifecycle.clone();
        }
        let fresh = create();
        if self
            .registry()
            .plugin::<dyn PluginInstance>(plugin.id())
            .is_some_and(|current| Arc::ptr_eq(&current, &plugin))
        {
            *lifecycle = fresh.clone();
        }
        fresh
    }

    pub(crate) fn directories(&self) -> &polymer_library::Directories {
        &self.state.directories
    }

    pub async fn configure(
        &self,
        plugin_id: &str,
        game: Value,
        user_configuration: Option<Value>,
    ) -> Result<Option<serde_json::Value>, PluginInvocationError> {
        let plugin = self
            .state
            .registry
            .plugin::<dyn EmulatorPluginInstance>(plugin_id)
            .ok_or_else(|| {
                PluginInvocationError::new(
                    "NotFoundError",
                    "UNKNOWN_PLUGIN",
                    format!("unknown plugin '{plugin_id}'"),
                )
            })?;
        let mut arguments = vec![game];
        if let Some(configuration) = user_configuration {
            arguments.push(configuration);
        }
        let cancellation = self.cancellation_token();
        let worker = self
            .worker_options(plugin.as_ref(), Default::default(), None)
            .await?;
        let result = self
            .run_plugin_worker(
                plugin.clone(),
                worker,
                cancellation,
                async move |runtime, entrypoint| {
                    invoke_optional_export(runtime, entrypoint, "onConfigure", arguments).await
                },
            )
            .await?;
        let Some(value) = result else {
            return Ok(None);
        };
        let mut layout = plugin
            .configuration_definition()
            .expand_layout(value)
            .map_err(PluginInvocationError::worker)?;
        self.settle_credentials(plugin.as_ref(), &mut layout)
            .await?;
        Ok(Some(layout))
    }

    /// Invokes a callable export using JSON-compatible structured data.
    /// Property segments are resolved lazily in the fresh worker isolate.
    pub async fn invoke(
        &self,
        plugin_id: &str,
        export_path: &[String],
        arguments: Vec<Value>,
    ) -> Result<Value, PluginInvocationError> {
        self.invoke_with_options(plugin_id, export_path, arguments, InvokeOptions::default())
            .await
            .map(|result| result.value)
    }

    /// Executes a scraper's async generator in a fresh isolate and validates
    /// every yielded object against the plugin manifest.
    pub async fn scrape(
        &self,
        plugin_id: &str,
        input: ScrapeInput,
        cancellation: PluginCancellationToken,
    ) -> Result<Vec<ScrapeResult>, PluginInvocationError> {
        let plugin = self.scraper(plugin_id)?;
        if !plugin.accepts(&input) {
            return Err(PluginInvocationError::new(
                "TypeError",
                "UNSATISFIED_REQUIREMENTS",
                format!("scraper '{plugin_id}' requirements are not satisfied"),
            ));
        }
        let worker = self
            .worker_options(plugin.as_ref(), Default::default(), None)
            .await?;
        let provided = plugin
            .provides()
            .iter()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>();
        self.run_plugin_worker(
            plugin.clone(),
            worker,
            cancellation,
            async move |runtime, entrypoint| {
                invoke_scrape_generator(runtime, entrypoint, &input, &provided).await
            },
        )
        .await
    }

    /// Whether a scraper's contents are ready, loading the plugin first when nothing has
    /// run it yet in this process. Contents that are not ready need a content refresh.
    pub async fn contents_ready(&self, plugin_id: &str) -> Result<bool, PluginInvocationError> {
        let plugin = self.scraper(plugin_id)?;
        self.exports(plugin_id).await?;
        Ok(self.lifecycle(plugin).ready.load(Ordering::Acquire))
    }

    fn scraper(
        &self,
        plugin_id: &str,
    ) -> Result<Arc<dyn ScraperPluginInstance>, PluginInvocationError> {
        self.state
            .registry
            .plugin::<dyn ScraperPluginInstance>(plugin_id)
            .ok_or_else(|| {
                PluginInvocationError::new(
                    "NotFoundError",
                    "UNKNOWN_SCRAPER",
                    format!("unknown scraper '{plugin_id}'"),
                )
            })
    }

    pub async fn invoke_with_options(
        &self,
        plugin_id: &str,
        export_path: &[String],
        arguments: Vec<Value>,
        options: InvokeOptions,
    ) -> Result<PluginInvocationResult, PluginInvocationError> {
        let cancellation = options
            .cancellation
            .unwrap_or_else(|| self.cancellation_token());
        let plugin = self
            .state
            .registry
            .plugin::<dyn PluginInstance>(plugin_id)
            .ok_or_else(|| {
                PluginInvocationError::new(
                    "NotFoundError",
                    "UNKNOWN_PLUGIN",
                    format!("unknown plugin '{plugin_id}'"),
                )
            })?;
        if export_path
            .last()
            .is_some_and(|name| name == "onListPlatforms")
        {
            return Ok(PluginInvocationResult {
                value: serde_json::json!(self.list_platforms(plugin_id).await?),
                prepared_filesystem: None,
                controller_session: None,
            });
        }
        if export_path.last().is_some_and(|name| {
            matches!(
                name.as_str(),
                "onCheckUpdates" | "onFetchUpdate" | "onImportResource"
            )
        }) {
            return Err(PluginInvocationError::worker("use the host update API"));
        }
        match ExportInvocation::parse(export_path)? {
            ExportInvocation::EmulatorLaunch { explicit_default } => {
                let emulator = self
                    .state
                    .registry
                    .plugin::<dyn EmulatorPluginInstance>(plugin_id)
                    .ok_or_else(|| {
                        PluginInvocationError::new(
                            "TypeError",
                            "NOT_AN_EMULATOR",
                            format!("plugin '{plugin_id}' is not an emulator"),
                        )
                    })?;
                let invocation = EmulatorLaunchInvocation::prepare(
                    emulator,
                    arguments,
                    options.storage,
                    options.quick_resume,
                    explicit_default,
                )?;
                return self.invoke_emulator_launch(invocation, cancellation).await;
            }
            ExportInvocation::Generic => {}
        }
        if plugin.class() == "platform"
            && export_path.last().is_some_and(|name| name == "onBootstrap")
        {
            return Err(PluginInvocationError::new(
                "TypeError",
                "BOOTSTRAP_REQUIRES_DEVICE",
                "Start bootstrap through console storage",
            ));
        }
        self.invoke_scoped(
            plugin,
            export_path,
            arguments,
            cancellation,
            None,
            options.storage,
        )
        .await
    }

    async fn invoke_emulator_launch(
        &self,
        invocation: EmulatorLaunchInvocation,
        cancellation: PluginCancellationToken,
    ) -> Result<PluginInvocationResult, PluginInvocationError> {
        let (mut result, session) = self
            .emulator_launch_with_cancellation(invocation, cancellation)
            .await?;
        let filesystem = result.filesystem.take();
        let retained_session = result.session.take().or(session);
        result.prepared_filesystem = None;
        let value = serde_json::to_value(result).map_err(PluginInvocationError::worker)?;
        Ok(PluginInvocationResult {
            value,
            prepared_filesystem: filesystem,
            controller_session: retained_session,
        })
    }

    pub(crate) async fn invoke_generic(
        &self,
        plugin: Arc<dyn PluginInstance>,
        export_path: &[String],
        arguments: Vec<Value>,
        cancellation: PluginCancellationToken,
        job: Option<Arc<polymer_library::jobs::JobHandle>>,
    ) -> Result<PluginInvocationResult, PluginInvocationError> {
        self.invoke_scoped(
            plugin,
            export_path,
            arguments,
            cancellation,
            job,
            Default::default(),
        )
        .await
    }

    async fn invoke_scoped(
        &self,
        plugin: Arc<dyn PluginInstance>,
        export_path: &[String],
        arguments: Vec<Value>,
        cancellation: PluginCancellationToken,
        job: Option<Arc<polymer_library::jobs::JobHandle>>,
        storage: StorageFactories,
    ) -> Result<PluginInvocationResult, PluginInvocationError> {
        let worker = self.worker_options(plugin.as_ref(), storage, None).await?;
        let path = export_path.to_vec();
        let value = self
            .run_plugin_worker(
                plugin.clone(),
                worker,
                cancellation,
                async move |runtime, entrypoint| {
                    invoke_export(runtime, entrypoint, &path, arguments, job).await
                },
            )
            .await?;
        Ok(PluginInvocationResult {
            value,
            prepared_filesystem: None,
            controller_session: None,
        })
    }

    async fn emulator_launch_with_cancellation(
        &self,
        invocation: EmulatorLaunchInvocation,
        cancellation: PluginCancellationToken,
    ) -> Result<(EmulatorLaunchArguments, Option<ControllerSession>), PluginInvocationError> {
        let mut worker = self
            .worker_options(
                invocation.plugin.as_ref(),
                invocation.storage.clone(),
                invocation.quick_resume.clone(),
            )
            .await?;
        worker.firmware.platform = invocation.arguments["console"].as_str().map(str::to_owned);
        worker.keys.platform = worker.firmware.platform.clone();
        let lifecycle = self.lifecycle(invocation.plugin.clone());
        self.run_with_control(cancellation.control, move |control| {
            ControllerActor::spawn(invocation, worker, lifecycle, control)
        })
        .await
    }

    /// Cancels queued and executing calls. Executing V8 isolates receive a
    /// thread-safe termination request.
    pub fn cancel_all(&self) {
        let controls = self
            .state
            .active
            .iter()
            .map(|entry| entry.value().clone())
            .collect::<Vec<_>>();
        for control in controls {
            control.cancel();
        }
    }

    async fn run_plugin_worker<T, F>(
        &self,
        plugin: Arc<dyn PluginInstance>,
        worker: WorkerOptions,
        cancellation: PluginCancellationToken,
        operation: F,
    ) -> Result<T, PluginInvocationError>
    where
        T: Send + 'static,
        F: AsyncFnOnce(&mut deno_core::JsRuntime, &str) -> Result<T, PluginInvocationError>
            + Send
            + 'static,
    {
        let entrypoint = plugin.entrypoint().to_string();
        let lifecycle = self.lifecycle(plugin);
        self.run_with_control(cancellation.control, move |control| {
            run_worker(
                entrypoint.clone(),
                worker,
                lifecycle,
                control,
                move |mut runtime| async move {
                    operation(runtime.js_runtime_mut(), &entrypoint).await
                },
            )
        })
        .await
    }

    async fn run_with_control<T, F>(
        &self,
        control: Arc<InvocationControl>,
        worker: F,
    ) -> Result<T, PluginInvocationError>
    where
        T: Send + 'static,
        F: FnOnce(Arc<InvocationControl>) -> Result<T, PluginInvocationError> + Send + 'static,
    {
        if self.state.shutdown.load(Ordering::Acquire) {
            return Err(PluginInvocationError::cancelled());
        }
        let call_id = self.state.next_call.fetch_add(1, Ordering::Relaxed);
        self.state.active.insert(call_id, control.clone());
        let mut guard = ActiveCallGuard {
            state: self.state.clone(),
            call_id,
            complete: false,
        };
        let permit = {
            let cancelled = control.cancelled_notification();
            tokio::pin!(cancelled);
            if control.is_cancelled() {
                return Err(PluginInvocationError::cancelled());
            }
            tokio::select! {
                permit = self.state.permits.clone().acquire_owned() => {
                    permit.map_err(|_| PluginInvocationError::cancelled())?
                }
                () = &mut cancelled => return Err(PluginInvocationError::cancelled()),
            }
        };
        if control.is_cancelled() {
            return Err(PluginInvocationError::cancelled());
        }
        let worker_control = control.clone();
        let result = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            worker(worker_control)
        })
        .await
        .map_err(PluginInvocationError::worker)?;
        if control.is_cancelled() {
            return Err(PluginInvocationError::cancelled());
        }
        guard.complete = true;
        result
    }
}

struct ActiveCallGuard {
    state: Arc<RuntimeState>,
    call_id: u64,
    complete: bool,
}

impl Drop for ActiveCallGuard {
    fn drop(&mut self) {
        if let Some((_, control)) = self.state.active.remove(&self.call_id)
            && !self.complete
        {
            control.cancel();
        }
    }
}
