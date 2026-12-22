use super::retained::{DenoCall, IdleEventLoop, RetainedIsolate};
use super::worker::{WorkerOptions, create_worker_runtime};
use super::{InvocationControl, PluginInvocationError, PluginLifecycle, PluginRuntimeHandle};
use crate::{plugin::PluginInstance, runtime::js::ExtensionFunction};
use actix::{Actor, Addr, AsyncContext, AtomicResponse, Context, Handler, System};
use polymer_pluginmanifest::ServiceEventName;
use serde::Serialize;
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::sync::mpsc;

const EVENT_TIMEOUT: Duration = Duration::from_secs(10);

/// A service plugin: a plugin that receives the host events it lists in `[service].events`.
pub trait ServicePluginInstance: PluginInstance {
    fn events(&self) -> &[ServiceEventName];
}

/// A host event delivered to a service plugin's `onEvent`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceEvent {
    pub name: ServiceEventName,
    /// The launch the event belongs to.
    pub launch: u32,
    pub launchable: Option<String>,
    /// When the host published the event, in milliseconds since the Unix epoch.
    pub at: u64,
    pub detail: Value,
}

/// The ordered queue of events waiting for one service plugin's worker.
pub(super) struct ServiceQueue {
    plugin: Arc<dyn ServicePluginInstance>,
    sender: mpsc::UnboundedSender<ServiceEvent>,
}

impl PluginRuntimeHandle {
    /// Queue `event` for every service plugin that lists it, starting their workers as
    /// needed. Events reach each plugin in the order they are published.
    pub fn publish_service_event(&self, event: ServiceEvent) {
        for plugin in self.registry().plugins::<dyn ServicePluginInstance>() {
            if !plugin.events().contains(&event.name) {
                continue;
            }
            let mut queue = self
                .state
                .services
                .entry(plugin.id().into())
                .or_insert_with(|| ServiceQueue {
                    plugin: plugin.clone(),
                    sender: mpsc::unbounded_channel().0,
                });
            if queue.sender.is_closed() || !Arc::ptr_eq(&queue.plugin, &plugin) {
                let (sender, events) = mpsc::unbounded_channel();
                tokio::spawn(self.clone().deliver_service_events(plugin.clone(), events));
                *queue = ServiceQueue { plugin, sender };
            }
            let _ = queue.sender.send(event.clone());
        }
    }

    /// Stop a service plugin's worker; its next event starts a new one.
    pub(super) fn stop_service(&self, plugin_id: &str) {
        self.state.services.remove(plugin_id);
    }

    async fn deliver_service_events(
        self,
        plugin: Arc<dyn ServicePluginInstance>,
        mut events: mpsc::UnboundedReceiver<ServiceEvent>,
    ) {
        let mut session: Option<ServiceSession> = None;
        let retired = self.registry().retired(plugin.clone());
        tokio::pin!(retired);
        while let Some(event) = tokio::select! {
            event = events.recv() => event,
            () = &mut retired => None,
        } {
            if !session
                .as_ref()
                .is_some_and(|session| session.client.connected())
            {
                session = self
                    .start_service(plugin.clone())
                    .await
                    .inspect_err(|error| {
                        tracing::warn!(plugin = %plugin.id(), %error, "service plugin failed to start");
                    })
                    .ok();
            }
            let Some(active) = &session else { continue };
            let name = event.name.as_str();
            match active.client.send(Deliver(event)).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    tracing::warn!(plugin = %plugin.id(), event = name, %error, "service plugin onEvent failed");
                }
                Err(error) => {
                    tracing::warn!(plugin = %plugin.id(), event = name, %error, "service plugin worker stopped");
                    session = None;
                }
            }
        }
    }

    async fn start_service(
        &self,
        plugin: Arc<dyn ServicePluginInstance>,
    ) -> Result<ServiceSession, PluginInvocationError> {
        let worker = self
            .worker_options(plugin.as_ref(), BTreeMap::new(), None)
            .await?;
        let lifecycle = self.lifecycle(plugin.clone());
        let control = Arc::new(InvocationControl::new());
        self.run_with_control(control, move |control| {
            ServiceActor::spawn(plugin, worker, lifecycle, control)
        })
        .await
    }
}

/// Owns a service plugin's worker thread; dropping it stops the worker.
struct ServiceSession {
    client: Addr<ServiceActor>,
    control: Arc<InvocationControl>,
}

impl Drop for ServiceSession {
    fn drop(&mut self) {
        self.control.cancel();
    }
}

/// A service plugin's isolate, retained for as long as its session.
struct ServiceActor {
    runtime: polymer_deno::Runtime,
    plugin: Arc<dyn ServicePluginInstance>,
    entrypoint: String,
    control: Arc<InvocationControl>,
}

impl ServiceActor {
    fn spawn(
        plugin: Arc<dyn ServicePluginInstance>,
        worker: WorkerOptions,
        lifecycle: Arc<PluginLifecycle>,
        control: Arc<InvocationControl>,
    ) -> Result<ServiceSession, PluginInvocationError> {
        let (started, startup) = std::sync::mpsc::sync_channel(1);
        let actor_control = control.clone();
        std::thread::Builder::new()
            .name("polymer-service-actor".to_owned())
            .spawn(move || {
                let system = System::new();
                let initialized = system.block_on(Self::initialize(
                    plugin,
                    worker,
                    lifecycle,
                    actor_control.clone(),
                ));
                let actor = match initialized {
                    Ok(actor) => actor,
                    Err(error) => {
                        let _ = started.send(Err(error));
                        return;
                    }
                };
                let address = system.block_on(async move {
                    let address = Self::create(move |ctx| {
                        ctx.set_mailbox_capacity(0);
                        actor
                    });
                    actix::spawn(async move {
                        if !actor_control.is_cancelled() {
                            actor_control.cancelled_notification().await;
                        }
                        System::current().stop();
                    });
                    address
                });
                if started.send(Ok(address)).is_ok()
                    && let Err(error) = system.run()
                {
                    tracing::error!(%error, "service plugin actor system failed");
                }
            })
            .map_err(PluginInvocationError::worker)?;
        let client = startup.recv().map_err(PluginInvocationError::worker)??;
        Ok(ServiceSession { client, control })
    }

    async fn initialize(
        plugin: Arc<dyn ServicePluginInstance>,
        worker: WorkerOptions,
        lifecycle: Arc<PluginLifecycle>,
        control: Arc<InvocationControl>,
    ) -> Result<Self, PluginInvocationError> {
        let entrypoint = plugin.entrypoint().to_string();
        let mut runtime = create_worker_runtime(&entrypoint, worker, lifecycle.storage.clone())?;
        let isolate = runtime.js_runtime_mut().v8_isolate().thread_safe_handle();
        if control.install_isolate(isolate) {
            return Err(PluginInvocationError::cancelled());
        }
        lifecycle.load(&mut runtime, &entrypoint).await?;
        if !lifecycle
            .loaded
            .get()
            .is_some_and(|exports| exports.contains("onEvent"))
        {
            return Err(PluginInvocationError::new(
                "TypeError",
                "MISSING_ON_EVENT",
                "service plugins that list [service].events must export onEvent",
            ));
        }
        tracing::info!(plugin = %plugin.id(), "polymer: service plugin session started");
        Ok(Self {
            runtime,
            plugin,
            entrypoint,
            control,
        })
    }
}

impl Actor for ServiceActor {
    type Context = Context<Self>;

    fn started(&mut self, ctx: &mut Self::Context) {
        ctx.spawn(IdleEventLoop);
    }

    fn stopped(&mut self, _: &mut Self::Context) {
        System::current().stop();
    }
}

impl RetainedIsolate for ServiceActor {
    const NAMESPACE: &'static str = "__polymerPluginRuntime";
    const CLOSED: &'static str = "service plugin session is closed";

    fn runtime(&mut self) -> &mut polymer_deno::Runtime {
        &mut self.runtime
    }

    fn control(&self) -> &InvocationControl {
        &self.control
    }

    fn plugin_id(&self) -> &str {
        self.plugin.id()
    }
}

#[derive(actix::Message)]
#[rtype(result = "Result<(), String>")]
struct Deliver(ServiceEvent);

impl Handler<Deliver> for ServiceActor {
    type Result = AtomicResponse<Self, Result<(), String>>;

    fn handle(&mut self, Deliver(event): Deliver, _: &mut Context<Self>) -> Self::Result {
        let runtime = self.runtime.js_runtime_mut();
        let call = [
            ExtensionFunction::argument(runtime, &self.entrypoint),
            ExtensionFunction::argument(runtime, "onEvent"),
            ExtensionFunction::argument(runtime, [event]),
        ]
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())
        .and_then(|arguments| {
            DenoCall::start(self, "invokeOptional", &arguments, EVENT_TIMEOUT, "onEvent")
        });
        DenoCall::completion(call)
    }
}
