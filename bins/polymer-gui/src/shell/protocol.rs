//! Messages exchanged between the window thread and the shell thread.

use crate::app::UserEvent;
use crate::inspector::elements::{Dispatch, ProtocolError, Reply};
use crate::shell::document::{GameViewStyle, MediaSignal};
use crate::window_manager::{EventLoopProxy, WindowCommand};
use kurbo::Rect;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Instant,
};
use tokio::sync::{
    mpsc::{UnboundedReceiver, UnboundedSender},
    oneshot,
};

use polymer_composition::{
    ShaderControl, ShellCompositionGroup, ShellRasterChunk, VideoControl, VideoSink, VideoSource,
};

/// Paint output published by Blitz without exposing its document or renderer.
#[derive(Clone)]
pub(crate) struct ShellFrame {
    pub raster_chunks: Vec<ShellRasterChunk>,
    pub composition_groups: Vec<ShellCompositionGroup>,
    pub surface_layout: Vec<TrackedSurfaceLayout>,
    pub width: u32,
    pub height: u32,
    pub mip_generation: u64,
    pub structure_revision: u64,
    pub captures: Vec<polymer_composition::ShellCapture>,
}

impl ShellFrame {
    /// Moves a secondary window's frame under that window's root group, with
    /// every group id carrying the window.
    fn into_window(mut self, window: u8) -> Self {
        let root = polymer_composition::window_root(window);
        let group = |id: Option<u64>| {
            Some(id.map_or(root, |id| polymer_composition::in_window(id, window)))
        };
        for chunk in &mut self.raster_chunks {
            chunk.id.owner = group(chunk.id.owner);
            chunk.group = group(chunk.group);
        }
        for composition in &mut self.composition_groups {
            composition.id = polymer_composition::in_window(composition.id, window);
            composition.parent = group(composition.parent).filter(|_| composition.id != root);
        }
        for surface in &mut self.surface_layout {
            surface.group = group(surface.group);
            if let Some(surface_group) = &mut surface.surface_group {
                surface_group.id = polymer_composition::in_window(surface_group.id, window);
                surface_group.parent = group(surface_group.parent);
            }
        }
        if self.composition_groups.iter().any(|group| group.id == root) {
            return self;
        }
        self.composition_groups.push(ShellCompositionGroup {
            id: root,
            parent: None,
            transform: kurbo::Affine::IDENTITY,
            projection: None,
            bounds: Rect::new(0.0, 0.0, f64::from(self.width), f64::from(self.height)),
            z_order: 0,
            opacity: 1.0,
            blend: peniko::Mix::Normal,
            hinted: false,
            animations: Vec::new(),
            shadow: None,
            backdrop_blur: None,
            filter: None,
        });
        self
    }

    /// One publication for every window, the main window's frame first.
    pub(crate) fn merge(main: Self, windows: impl IntoIterator<Item = (u8, Self)>) -> Self {
        windows
            .into_iter()
            .fold(main, |mut merged, (window, frame)| {
                let frame = frame.into_window(window);
                merged.raster_chunks.extend(frame.raster_chunks);
                merged.composition_groups.extend(frame.composition_groups);
                merged.surface_layout.extend(frame.surface_layout);
                merged.structure_revision = merged
                    .structure_revision
                    .wrapping_add(frame.structure_revision);
                merged
            })
    }
}

/// Immutable compositor-facing layout published by the shell DOM.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TrackedSurfaceLayout {
    pub node_id: usize,
    pub source: TrackedSource,
    pub bounds: Rect,
    pub z_order: i32,
    pub group: Option<u64>,
    pub corner_radius: f32,
    pub style: Option<GameViewStyle>,
    pub opacity: f32,
    pub surface_group: Option<SurfaceGroupBounds>,
}

/// The `<tracked-surface-group>` box that encloses a tracked surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SurfaceGroupBounds {
    pub id: u64,
    pub bounds: Rect,
    /// Nearest composition group that contains the whole surface group.
    pub parent: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum TrackedSource {
    Target(u64),
}

/// Index of each launch surface that composes into a surface group.
pub(crate) type LaunchSurfaceGroups = std::collections::HashMap<u32, u64>;

/// A pointer position in physical pixels and when the window received it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PointerSample {
    pub x: f64,
    pub y: f64,
    pub at: Instant,
}

/// A window pointer transition. Blitz derives click, over, out, enter, and
/// leave from these.
#[derive(Clone, Copy, Debug)]
pub(crate) enum PointerKind {
    Down,
    Up,
    Cancel,
    Move,
}

/// Window input in physical pixels, dispatched to the document in order.
pub(crate) enum ShellInput {
    Pointer {
        finger: Option<(u64, bool)>,
        kind: PointerKind,
        sample: PointerSample,
        button: u8,
        buttons: u8,
        ctrl_key: bool,
        shift_key: bool,
    },
    Wheel {
        x: f32,
        y: f32,
        horizontal: i32,
        vertical: i32,
        ctrl_key: bool,
        shift_key: bool,
        alt_key: bool,
    },
    Key {
        pressed: bool,
        key: String,
        code: String,
        repeat: bool,
        alt_key: bool,
        ctrl_key: bool,
        shift_key: bool,
    },
    Ime(blitz_traits::events::BlitzImeEvent),
    Paste(String),
    PointerLeft,
}

impl ShellInput {
    /// The position of a pointer move, which a later move may coalesce.
    pub(crate) fn pointer_move(&self) -> Option<PointerSample> {
        match self {
            Self::Pointer {
                finger: None,
                kind: PointerKind::Move,
                sample,
                ..
            } => Some(*sample),
            _ => None,
        }
    }
}

pub(crate) enum ShellCommand {
    /// The user changed the native control standing for the element with
    /// script id `node`.
    NativeControl {
        node: u64,
        value: polymer_composition::NativeControlValue,
    },
    /// `sequence` is present when the window thread holds the event until
    /// script decides whether it claims it.
    Input {
        sequence: Option<u64>,
        /// `None` targets the window that last received input.
        window: Option<u8>,
        input: ShellInput,
    },
    Focus {
        window: u8,
        focused: bool,
    },
    Resize {
        window: u8,
        width: u32,
        height: u32,
        scale_factor: f32,
    },
    Invalidate,
    /// Replies with each launch surface's group, or the index of the first
    /// launch surface that does not attach to its shell tracked-surface element.
    ValidateLaunch {
        options: serde_json::Value,
        reply: oneshot::Sender<Result<LaunchSurfaceGroups, u32>>,
    },
    Inspect {
        dispatch: Dispatch,
        reply: oneshot::Sender<Result<Reply, ProtocolError>>,
    },
    Media(MediaSignal),
    /// The user closed a window script opened.
    CloseWindow(u8),
    Wake,
    Shutdown,
}

/// How script handled a held input event.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct InputOutcome {
    pub claimed: bool,
    pub over_tracked_surface: bool,
}

pub(crate) enum ShellEvent {
    Frame(ShellFrame),
    InputSettled {
        sequence: u64,
        outcome: InputOutcome,
    },
    Video {
        id: u64,
        request: VideoRequest,
    },
    Shader {
        target: ShaderTarget,
        control: ShaderControl,
    },
    Capture {
        index: u32,
        reply: oneshot::Sender<SurfaceCapture>,
    },
    DialogParent {
        reply: oneshot::Sender<Option<polymer_composition::DialogParent>>,
    },
    /// Script opened a window for the document in `window`.
    OpenWindow {
        window: u8,
        title: String,
        width: u32,
        height: u32,
        titlebar: bool,
    },
    /// Script closed a window it opened.
    CloseWindow(u8),
    FocusWindow(u8),
    /// A press on a `<select>` marked for a native control.
    NativeMenu(polymer_composition::NativeControl),
    /// The switches and sliders of a window to show as native controls.
    NativeWidgets(u8, Vec<polymer_composition::NativeWidget>),
    ControlWindow(u8, polymer_deno::polymer::overlay::WindowControl),
}

pub(crate) type SurfaceCapture = Result<Option<polymer_runtime::RgbaScreenshot>, String>;

/// The shell element a shader preset is attached to.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum ShaderTarget {
    /// A `<tracked-surface-group>`, by its surface-group id.
    Group(u64),
    /// A `<tracked-surface>` presented on its own, by its node id.
    Surface(u64),
}

pub(crate) enum VideoRequest {
    Open {
        source: VideoSource,
        sink: VideoSink,
    },
    Control(VideoControl),
    Close,
}

/// Sends commands to the shell thread. Every command wakes it.
#[derive(Clone)]
pub(crate) struct ShellInbox(UnboundedSender<ShellCommand>);

impl ShellInbox {
    pub(super) fn new() -> (Self, UnboundedReceiver<ShellCommand>) {
        let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
        (Self(sender), receiver)
    }

    pub(crate) fn send(&self, command: ShellCommand) {
        let _ = self.0.send(command);
    }

    pub(crate) fn wake(&self) {
        self.send(ShellCommand::Wake);
    }
}

/// Delivers shell events to the window thread, posting at most one wake per
/// drain so a burst of frames and input outcomes costs one message.
#[derive(Clone)]
pub(crate) struct ShellOutbox {
    events: mpsc::Sender<ShellEvent>,
    signalled: Arc<AtomicBool>,
    reload: Arc<AtomicBool>,
    proxy: EventLoopProxy<UserEvent>,
}

impl ShellOutbox {
    pub(super) fn new(proxy: EventLoopProxy<UserEvent>) -> (Self, ShellEvents) {
        let (events, received) = mpsc::channel();
        let signalled = Arc::new(AtomicBool::new(false));
        let reload = Arc::new(AtomicBool::new(false));
        let outbox = Self {
            events,
            signalled: signalled.clone(),
            reload: reload.clone(),
            proxy,
        };
        (
            outbox,
            ShellEvents {
                events: received,
                signalled,
                reload,
            },
        )
    }

    pub(crate) fn send(&self, event: ShellEvent) {
        if self.events.send(event).is_ok() {
            self.signal();
        }
    }

    /// Tells the window thread that script asked for the shell to reload.
    pub(super) fn request_reload(&self) {
        self.reload.store(true, Ordering::Release);
        self.signal();
    }

    fn signal(&self) {
        if !self.signalled.swap(true, Ordering::AcqRel) {
            let _ = self
                .proxy
                .send_event(UserEvent::Window(WindowCommand::ShellUpdated));
        }
    }
}

/// The window thread's end of a `ShellOutbox`.
pub(super) struct ShellEvents {
    events: mpsc::Receiver<ShellEvent>,
    signalled: Arc<AtomicBool>,
    reload: Arc<AtomicBool>,
}

impl ShellEvents {
    /// Takes every event published since the last drain, re-arming the wake.
    pub(super) fn drain(&self) -> mpsc::TryIter<'_, ShellEvent> {
        self.signalled.store(false, Ordering::Release);
        self.events.try_iter()
    }

    pub(super) fn reload_requested(&self) -> bool {
        self.reload.load(Ordering::Acquire)
    }
}
