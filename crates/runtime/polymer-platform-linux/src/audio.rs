use crate::process::TreeMembership;
use pipewire::{
    self as pw,
    node::Node,
    registry::{GlobalObject, Registry},
    spa::{
        param::ParamType,
        pod::{Object, Pod, Property, Value, serialize::PodSerializer},
        utils::{SpaTypes, dict::DictRef},
    },
    types::ObjectType,
};
use polymer_platform::{AudioState, NormalizedVolume};
use std::{
    cell::RefCell,
    collections::HashMap,
    io,
    rc::Rc,
    sync::{Arc, Mutex},
    thread::JoinHandle,
};

#[derive(Default)]
struct SharedAudio {
    audio: Mutex<AudioState>,
    wake: std::sync::OnceLock<Arc<dyn Fn() + Send + Sync>>,
}

impl SharedAudio {
    fn update(&self, apply: impl FnOnce(&mut AudioState)) {
        apply(&mut self.audio.lock().unwrap());
        if let Some(wake) = self.wake.get() {
            wake();
        }
    }
}

enum Command {
    Apply,
    Quit,
}

/// The guest's volume, applied to every PipeWire output stream its process
/// tree opens, including streams it opens later.
pub(crate) struct GuestAudio {
    state: Arc<SharedAudio>,
    commands: pw::channel::Sender<Command>,
    worker: Option<JoinHandle<()>>,
}

impl GuestAudio {
    pub fn start(membership: TreeMembership) -> io::Result<Self> {
        let state = Arc::<SharedAudio>::default();
        let (commands, receiver) = pw::channel::channel();
        let shared = state.clone();
        let worker = std::thread::Builder::new()
            .name("polymer-linux-audio".into())
            .spawn(move || {
                if let Err(error) = StreamWorker::run(membership, shared, receiver) {
                    tracing::warn!(%error, "polymer: guest volume control is unavailable");
                }
            })?;
        Ok(Self {
            state,
            commands,
            worker: Some(worker),
        })
    }

    pub fn on_change(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        let _ = self.state.wake.set(wake);
    }

    pub fn state(&self) -> AudioState {
        *self.state.audio.lock().unwrap()
    }

    pub fn set_volume(&self, volume: NormalizedVolume) -> io::Result<()> {
        self.state.audio.lock().unwrap().volume = volume;
        self.apply()
    }

    pub fn set_muted(&self, muted: bool) -> io::Result<()> {
        self.state.audio.lock().unwrap().muted = muted;
        self.apply()
    }

    fn apply(&self) -> io::Result<()> {
        if !self.state.audio.lock().unwrap().available {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "PipeWire is unavailable",
            ));
        }
        self.commands
            .send(Command::Apply)
            .map_err(|_| io::Error::other("the PipeWire worker has stopped"))
    }
}

impl Drop for GuestAudio {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Quit);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Runs on the PipeWire main loop, which owns every proxy.
struct StreamWorker {
    membership: TreeMembership,
    state: Arc<SharedAudio>,
    clients: HashMap<u32, u32>,
    streams: HashMap<u32, Node>,
}

impl StreamWorker {
    const OUTPUT_STREAM: &str = "Stream/Output/Audio";
    /// Read by PipeWire from the client's socket, so it is a PID in the
    /// host's namespace even for sandboxed clients, unlike the PID clients
    /// report themselves.
    const HOST_PID: &str = "pipewire.sec.pid";

    fn run(
        membership: TreeMembership,
        state: Arc<SharedAudio>,
        receiver: pw::channel::Receiver<Command>,
    ) -> Result<(), pw::Error> {
        pw::init();
        let main_loop = pw::main_loop::MainLoopRc::new(None)?;
        let context = pw::context::ContextRc::new(&main_loop, None)?;
        let core = context.connect_rc(None)?;
        let registry = core.get_registry_rc()?;
        let worker = Rc::new(RefCell::new(Self {
            membership,
            state: state.clone(),
            clients: HashMap::new(),
            streams: HashMap::new(),
        }));
        let _registry = registry
            .add_listener_local()
            .global({
                let worker = worker.clone();
                let registry = registry.downgrade();
                move |global| {
                    if let Some(registry) = registry.upgrade() {
                        worker.borrow_mut().global(&registry, global);
                    }
                }
            })
            .global_remove({
                let worker = worker.clone();
                move |id| worker.borrow_mut().remove(id)
            })
            .register();
        let _commands = receiver.attach(main_loop.loop_(), {
            let main_loop = main_loop.downgrade();
            move |command| match command {
                Command::Apply => worker.borrow().apply_all(),
                Command::Quit => {
                    if let Some(main_loop) = main_loop.upgrade() {
                        main_loop.quit();
                    }
                }
            }
        });
        state.update(|s| s.available = true);
        main_loop.run();
        state.update(|s| s.available = false);
        Ok(())
    }

    fn global(&mut self, registry: &Registry, global: &GlobalObject<&DictRef>) {
        let Some(props) = global.props else {
            return;
        };
        match global.type_ {
            ObjectType::Client => {
                let pid = [Self::HOST_PID, "application.process.id"]
                    .iter()
                    .find_map(|key| props.get(key)?.parse().ok());
                if let Some(pid) = pid {
                    self.clients.insert(global.id, pid);
                }
            }
            ObjectType::Node if props.get("media.class") == Some(Self::OUTPUT_STREAM) => {
                self.stream(registry, global, props);
            }
            _ => {}
        }
    }

    fn stream(&mut self, registry: &Registry, global: &GlobalObject<&DictRef>, props: &DictRef) {
        let client = props.get("client.id").and_then(|id| id.parse().ok());
        let pid = client.and_then(|client: u32| self.clients.get(&client).copied());
        if !pid.is_some_and(|pid| self.membership.contains(pid)) {
            return;
        }
        let Ok(node) = registry.bind::<Node, _>(global) else {
            return;
        };
        self.apply(&node);
        self.streams.insert(global.id, node);
        self.state
            .update(|s| s.active_sessions = self.streams.len());
    }

    fn remove(&mut self, id: u32) {
        self.clients.remove(&id);
        if self.streams.remove(&id).is_some() {
            self.state
                .update(|s| s.active_sessions = self.streams.len());
        }
    }

    fn apply_all(&self) {
        for node in self.streams.values() {
            self.apply(node);
        }
    }

    /// Sets the stream's own volume, cubed as PipeWire's volume controls are,
    /// leaving its per-channel volumes to the user's mixer.
    fn apply(&self, node: &Node) {
        let state = *self.state.audio.lock().unwrap();
        let props = Value::Object(Object {
            type_: SpaTypes::ObjectParamProps.as_raw(),
            id: ParamType::Props.as_raw(),
            properties: vec![
                Property::new(
                    pw::spa::sys::SPA_PROP_volume,
                    Value::Float(state.volume.get().powi(3)),
                ),
                Property::new(pw::spa::sys::SPA_PROP_mute, Value::Bool(state.muted)),
            ],
        });
        let Ok((bytes, _)) = PodSerializer::serialize(std::io::Cursor::new(Vec::new()), &props)
        else {
            return;
        };
        if let Some(pod) = Pod::from_bytes(bytes.get_ref()) {
            node.set_param(ParamType::Props, 0, pod);
        }
    }
}
