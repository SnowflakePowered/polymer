//! The shell thread. It owns the Blitz document and its Deno realm, runs
//! Deno's event loop on its own Tokio runtime, and paints when the document
//! changes or animates.

mod input;

use super::{
    ShellSessionFactory, ShellSource,
    document::{SharedShellDocument, ShellDocument, ShellDocuments},
    protocol::{
        LaunchSurfaceGroups, ShellCommand, ShellEvent, ShellFrame, ShellInbox, ShellOutbox,
    },
    runtime::{PolymerNotificationSender, ShellRuntime, ShellRuntimeOptions, deno::WindowOpener},
};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    error::Error,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll},
    time::{Duration, Instant},
};
use tokio::sync::{mpsc::UnboundedReceiver, oneshot};

/// V8 runs with `--stack-size=4096` (KiB), so its thread needs the same
/// headroom the window thread's 8 MiB stack provided.
const SHELL_STACK_SIZE: usize = 8 << 20;
/// Lower bound between two frames, so a burst of script mutations paints
/// once instead of once per task.
const MIN_FRAME_SPACING: Duration = Duration::from_millis(4);

pub(super) struct ShellStart {
    pub factory: ShellSessionFactory,
    pub source: ShellSource,
    pub commands: polymer_runtime::FrontendCommands,
    pub inbox: ShellInbox,
    pub received: UnboundedReceiver<ShellCommand>,
    pub outbox: ShellOutbox,
}

pub(super) struct ShellStarted {
    pub notifications: PolymerNotificationSender,
    pub inspector_address: std::net::SocketAddr,
}

type StartReply = oneshot::Sender<Result<ShellStarted, String>>;
type StartReceiver = oneshot::Receiver<Result<ShellStarted, String>>;

pub(super) struct ShellHost {
    documents: ShellDocuments,
    /// The window that last received input, which takes input not addressed
    /// to a window.
    active_window: u8,
    /// The newest frame of each window, republished together whenever any
    /// of them changes.
    frames: BTreeMap<u8, ShellFrame>,
    runtime: ShellRuntime,
    commands: UnboundedReceiver<ShellCommand>,
    outbox: ShellOutbox,
    frame_timer: Pin<Box<tokio::time::Sleep>>,
    last_frame: Instant,
    paint_requested: bool,
    reload_reported: bool,
}

impl ShellHost {
    pub(super) fn spawn(
        start: ShellStart,
    ) -> std::io::Result<(std::thread::JoinHandle<()>, StartReceiver)> {
        let (ready, started) = oneshot::channel();
        let thread = std::thread::Builder::new()
            .name("polymer-shell".into())
            .stack_size(SHELL_STACK_SIZE)
            .spawn(move || Self::run(start, ready))?;
        Ok((thread, started))
    }

    fn run(start: ShellStart, ready: StartReply) {
        let executor = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(executor) => executor,
            Err(error) => {
                let _ = ready.send(Err(error.to_string()));
                return;
            }
        };
        executor.block_on(async move {
            match Self::start(start).await {
                Ok((mut host, started)) => {
                    let _ = ready.send(Ok(started));
                    std::future::poll_fn(|cx| host.poll(cx)).await;
                }
                Err(error) => {
                    let _ = ready.send(Err(error.to_string()));
                }
            }
        });
    }

    async fn start(start: ShellStart) -> Result<(Self, ShellStarted), Box<dyn Error>> {
        let ShellStart {
            factory,
            source,
            commands: frontend,
            inbox,
            received,
            outbox,
        } = start;
        let opener = WindowOpener {
            factory: factory.document.clone(),
            base_url: source.base_url.clone(),
            theme: source.theme.clone(),
            inbox: inbox.clone(),
            outbox: outbox.clone(),
        };
        let documents = ShellDocuments::default();
        documents.insert(SharedShellDocument(Rc::new(RefCell::new(
            factory.document.create(&source, 0, inbox, outbox.clone()),
        ))));
        let (runtime, notifications) = ShellRuntime::start(
            documents.clone(),
            opener,
            ShellRuntimeOptions {
                debug: factory.debug,
                html: source.html,
                source_name: source.base_url,
                commands: frontend,
                plugin_runtime: factory.plugin_runtime,
                local_storage: factory.local_storage,
                library: factory.library,
                input_sources: factory.input_sources,
                controller_api: factory.controller_api,
            },
        )
        .await?;
        let started = ShellStarted {
            notifications,
            inspector_address: runtime.inspector_address(),
        };
        let host = Self {
            documents,
            active_window: 0,
            frames: BTreeMap::new(),
            runtime,
            commands: received,
            outbox,
            frame_timer: Box::pin(tokio::time::sleep(Duration::ZERO)),
            last_frame: Instant::now() - MIN_FRAME_SPACING,
            paint_requested: true,
            reload_reported: false,
        };
        Ok((host, started))
    }

    /// One turn of the shell thread: commands, one event-loop pass, and at
    /// most one paint. Painting publishes layout to script, so it wakes the
    /// next turn to poll the event loop again after handling commands.
    fn poll(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        if self.receive(cx) {
            return Poll::Ready(());
        }
        self.runtime.poll_event_loop(cx);
        self.report_reload();
        if self.paint(cx) {
            cx.waker().wake_by_ref();
        }
        Poll::Pending
    }

    /// Handles every queued command. Consecutive pointer moves collapse into
    /// the newest one, which settles every move it replaced and carries their
    /// positions as coalesced events. Returns true once the window thread
    /// asks the shell to stop.
    fn receive(&mut self, cx: &mut Context<'_>) -> bool {
        let mut batch = Vec::new();
        loop {
            match self.commands.poll_recv(cx) {
                Poll::Ready(Some(command)) => batch.push(command),
                Poll::Ready(None) => return true,
                Poll::Pending => break,
            }
        }
        let mut replaced = Vec::new();
        let mut coalesced = Vec::new();
        let mut batch = batch.into_iter().peekable();
        while let Some(command) = batch.next() {
            match command {
                ShellCommand::Input {
                    sequence,
                    window,
                    input,
                } => {
                    let window = window.unwrap_or(self.active_window);
                    let superseded = input.pointer_move().filter(|_| {
                        batch.peek().is_some_and(|next| {
                            matches!(next, ShellCommand::Input { input, window: next_window, .. }
                                if input.pointer_move().is_some() && *next_window == Some(window))
                        })
                    });
                    if let Some(sample) = superseded {
                        replaced.extend(sequence);
                        coalesced.push(sample);
                        continue;
                    }
                    self.active_window = window;
                    let outcome = self.dispatch(window, input, std::mem::take(&mut coalesced));
                    for sequence in replaced.drain(..).chain(sequence) {
                        self.outbox
                            .send(ShellEvent::InputSettled { sequence, outcome });
                    }
                }
                ShellCommand::Shutdown => return true,
                command => self.handle(command),
            }
        }
        false
    }

    fn handle(&mut self, command: ShellCommand) {
        match command {
            ShellCommand::Focus { window, focused } => {
                self.runtime.dispatch_window_focus(window, focused);
            }
            ShellCommand::Resize {
                window,
                width,
                height,
                scale_factor,
            } => {
                if let Some(document) = self.documents.get(window) {
                    document.resize(&mut self.runtime, width, height, scale_factor);
                }
            }
            ShellCommand::Invalidate => {
                for document in self.documents.all() {
                    document.0.borrow_mut().invalidate();
                }
            }
            ShellCommand::ValidateLaunch { options, reply } => {
                let _ = reply.send(self.launch_surface_groups(options));
            }
            ShellCommand::Inspect { dispatch, reply } => {
                let _ = reply.send(Ok(dispatch.handle(&self.documents.primary().0.borrow())));
            }
            ShellCommand::Media(signal) => {
                let events = self.documents.primary().0.borrow_mut().media_signal(signal);
                if let Some(events) = events {
                    self.runtime.dispatch_media(0, events);
                }
            }
            ShellCommand::CloseWindow(window) => {
                if window != 0 && self.documents.remove(window).is_some() {
                    self.runtime.window_closed(window);
                }
                self.paint_requested = true;
            }
            ShellCommand::NativeControl { node, value } => {
                let value = match value {
                    polymer_composition::NativeControlValue::Item(selected) => {
                        self.documents.node(node as f64).and_then(|(document, id)| {
                            document.0.borrow().native_option_value(id, selected)
                        })
                    }
                    polymer_composition::NativeControlValue::Number(value) => {
                        Some(value.to_string())
                    }
                };
                if let Some(value) = value {
                    self.runtime.dispatch_change(node as usize, &value);
                }
                self.paint_requested = true;
            }
            ShellCommand::Wake => self.paint_requested = true,
            ShellCommand::Input { .. } | ShellCommand::Shutdown => {}
        }
    }

    fn launch_surface_groups(
        &self,
        options: serde_json::Value,
    ) -> Result<LaunchSurfaceGroups, u32> {
        let Ok(plan) = serde_json::from_value::<crate::launch::AttachedLaunchPlan>(options) else {
            return Ok(LaunchSurfaceGroups::new());
        };
        plan.surfaces
            .iter()
            .filter_map(|surface| {
                let document = self
                    .documents
                    .get(ShellDocument::slot_of(surface.attach as u64));
                let Some(document) = document else {
                    return Some(Err(surface.index));
                };
                let document = document.0.borrow();
                if !document.validates_attachment(surface.attach, surface.index) {
                    return Some(Err(surface.index));
                }
                let group = document.attachment_surface_group(surface.attach)?;
                Some(Ok((surface.index, group)))
            })
            .collect()
    }

    fn report_reload(&mut self) {
        if !self.reload_reported && self.runtime.reload_requested() {
            self.reload_reported = true;
            self.outbox.request_reload();
        }
    }

    /// When the next frame should be painted: promptly after a change, no
    /// sooner than `MIN_FRAME_SPACING` after the last frame, and on Blitz's
    /// animation clock while it animates.
    fn paint_due(&self, now: Instant) -> Option<Instant> {
        let documents = self.documents.all();
        let needs_paint = documents
            .iter()
            .any(|document| document.0.borrow().needs_paint());
        let changed = (self.paint_requested || needs_paint)
            .then(|| (self.last_frame + MIN_FRAME_SPACING).max(now));
        let animation = documents
            .iter()
            .filter_map(|document| document.0.borrow().next_animation_frame())
            .min();
        match (changed, animation) {
            (Some(changed), Some(animation)) => Some(changed.min(animation)),
            (changed, animation) => changed.or(animation),
        }
    }

    /// Paints when a frame is due, otherwise arms the frame timer. Returns
    /// true when it ran script, which needs another event-loop turn.
    fn paint(&mut self, cx: &mut Context<'_>) -> bool {
        let Some(due) = self.paint_due(Instant::now()) else {
            return false;
        };
        if due > Instant::now() {
            self.frame_timer
                .as_mut()
                .reset(tokio::time::Instant::from_std(due));
            if self.frame_timer.as_mut().poll(cx).is_pending() {
                return false;
            }
        }
        self.paint_requested = false;
        self.last_frame = Instant::now();
        let mut changed = false;
        for document in self.documents.all() {
            changed |= document.0.borrow_mut().take_video_frame();
            if let Some(frame) = document.produce_frame(&mut self.runtime) {
                self.frames.insert(document.slot(), frame);
                changed = true;
            }
        }
        let windows = self.frames.len();
        self.frames
            .retain(|window, _| self.documents.get(*window).is_some());
        changed |= windows != self.frames.len();
        if changed && let Some(main) = self.frames.get(&0) {
            let windows = self
                .frames
                .range(1..)
                .map(|(window, frame)| (*window, frame.clone()));
            let frame = ShellFrame::merge(main.clone(), windows);
            self.outbox.send(ShellEvent::Frame(frame));
        }
        true
    }
}
