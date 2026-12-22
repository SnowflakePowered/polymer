use pipewire::{
    self as pw,
    metadata::{Metadata, MetadataListener},
    types::ObjectType,
};
use std::{
    cell::RefCell,
    io,
    rc::Rc,
    sync::{Arc, mpsc},
    thread::JoinHandle,
};

type ChangeCallback = Arc<dyn Fn() + Send + Sync>;

pub struct DefaultOutputWatcher {
    quit: pw::channel::Sender<()>,
    worker: Option<JoinHandle<()>>,
}

impl DefaultOutputWatcher {
    const METADATA_NAME: &str = "default";
    const DEFAULT_SINK: &str = "default.audio.sink";

    pub fn new(on_change: impl Fn() + Send + Sync + 'static) -> io::Result<Self> {
        let (quit, receiver) = pw::channel::channel();
        let (ready, started) = mpsc::channel();
        let on_change: ChangeCallback = Arc::new(on_change);
        let worker = std::thread::Builder::new()
            .name("polymer-output-watcher".into())
            .spawn(move || {
                if let Err(error) = Self::run(on_change, receiver, &ready) {
                    let _ = ready.send(Err(io::Error::other(error.to_string())));
                }
            })?;
        started
            .recv()
            .map_err(|_| io::Error::other("the PipeWire output watcher stopped"))??;
        Ok(Self {
            quit,
            worker: Some(worker),
        })
    }

    fn run(
        on_change: ChangeCallback,
        receiver: pw::channel::Receiver<()>,
        ready: &mpsc::Sender<io::Result<()>>,
    ) -> Result<(), pw::Error> {
        pw::init();
        let main_loop = pw::main_loop::MainLoopRc::new(None)?;
        let context = pw::context::ContextRc::new(&main_loop, None)?;
        let core = context.connect_rc(None)?;
        let registry = core.get_registry_rc()?;
        let metadata = Rc::new(RefCell::new(None::<(Metadata, MetadataListener)>));
        let _registry = registry
            .add_listener_local()
            .global({
                let metadata = metadata.clone();
                let registry = registry.downgrade();
                move |global| {
                    let Some(registry) = registry.upgrade() else {
                        return;
                    };
                    let name = global.props.and_then(|props| props.get("metadata.name"));
                    if global.type_ != ObjectType::Metadata || name != Some(Self::METADATA_NAME) {
                        return;
                    }
                    let Ok(proxy) = registry.bind::<Metadata, _>(global) else {
                        return;
                    };
                    let current = RefCell::new(None::<String>);
                    let on_change = on_change.clone();
                    let listener = proxy
                        .add_listener_local()
                        .property(move |_, key, _, value| {
                            if key == Some(Self::DEFAULT_SINK) {
                                let previous = current.replace(value.map(str::to_owned));
                                if previous.is_some() && previous.as_deref() != value {
                                    on_change();
                                }
                            }
                            0
                        })
                        .register();
                    *metadata.borrow_mut() = Some((proxy, listener));
                }
            })
            .register();
        let _quit = receiver.attach(main_loop.loop_(), {
            let main_loop = main_loop.downgrade();
            move |()| {
                if let Some(main_loop) = main_loop.upgrade() {
                    main_loop.quit();
                }
            }
        });
        let _ = ready.send(Ok(()));
        main_loop.run();
        Ok(())
    }
}

impl Drop for DefaultOutputWatcher {
    fn drop(&mut self) {
        let _ = self.quit.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
