use crate::{SurfaceManager, TrackedSurfaceId};
use crossfire::{MRx, MTx, mpmc};
use parking_lot::RwLock;
use polymer_ipc::StreamReady;
use polymer_protocol::{
    FrameReady, GraphicsHook, GuestInput, GuestWindowId, HotkeyChord,
    input::{HostInputEvent, HostPointerInput, PointerPhase, PointerSource},
};
use std::{
    fmt, io,
    sync::{Arc, Weak},
    time::Duration,
};
use watchable::{TimeoutError, Watchable, Watcher};

pub type SurfaceEventSender = MTx<mpmc::List<SurfaceEvent>>;
pub type SurfaceEventReceiver = MRx<mpmc::List<SurfaceEvent>>;

pub trait SurfaceInputSink: Send + Sync {
    fn send_input(&self, input: GuestInput) -> io::Result<()>;
}

pub trait SurfaceSource {
    fn subscribe_surfaces(&self) -> SurfaceEventReceiver;
}

#[derive(Clone, Copy, Debug)]
pub struct SurfaceFrameUpdate {
    pub generation: u64,
    pub frame: FrameReady,
}

pub struct SurfaceFrameReceiver {
    generation: u64,
    receiver: Watcher<Option<FrameReady>>,
}

impl SurfaceFrameReceiver {
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    pub fn latest(&self) -> Option<SurfaceFrameUpdate> {
        (*self.receiver.peek()).map(|frame| SurfaceFrameUpdate {
            generation: self.generation,
            frame,
        })
    }

    pub async fn next_frame(&mut self) -> Result<SurfaceFrameUpdate, SurfaceError> {
        self.receiver
            .next_value_async()
            .await
            .map_err(|_| SurfaceError::Unavailable)?
            .map(|frame| SurfaceFrameUpdate {
                generation: self.generation,
                frame,
            })
            .ok_or(SurfaceError::Unavailable)
    }

    pub fn try_next_frame(&mut self) -> Result<Option<SurfaceFrameUpdate>, SurfaceError> {
        self.next_frame_timeout(Duration::ZERO)
    }

    pub fn next_frame_timeout(
        &mut self,
        timeout: Duration,
    ) -> Result<Option<SurfaceFrameUpdate>, SurfaceError> {
        match self.receiver.watch_timeout(timeout) {
            Ok(()) => Ok(self.receiver.get().map(|frame| SurfaceFrameUpdate {
                generation: self.generation,
                frame,
            })),
            Err(TimeoutError::Timeout) => Ok(None),
            Err(TimeoutError::Disconnected) => Err(SurfaceError::Unavailable),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SurfacePointerUpdate {
    pub source: PointerSource,
    pub phase: PointerPhase,
    pub pointer_id: u32,
    pub x: i32,
    pub y: i32,
    pub coordinate_width: u32,
    pub coordinate_height: u32,
    pub button: u32,
    pub buttons: u32,
    pub wheel_horizontal: i32,
    pub wheel_vertical: i32,
    pub timestamp: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct SurfaceSnapshot {
    pub(crate) generation: u64,
    pub(crate) protocol_surface_id: u64,
    pub(crate) target_window: i64,
    pub(crate) backend: GraphicsHook,
    pub(crate) active: bool,
}

pub(crate) struct SurfaceShared {
    pub(crate) snapshot: RwLock<SurfaceSnapshot>,
    pub(crate) input: Weak<dyn SurfaceInputSink>,
    pub(crate) frames: RwLock<Watchable<Option<FrameReady>>>,
}

#[derive(Clone)]
pub struct TrackedSurfaceHandle {
    pub(crate) id: TrackedSurfaceId,
    pub(crate) shared: Arc<SurfaceShared>,
}

impl TrackedSurfaceHandle {
    pub const fn id(&self) -> TrackedSurfaceId {
        self.id
    }

    pub fn backend(&self) -> GraphicsHook {
        self.snapshot().backend
    }

    pub fn target_window(&self) -> Option<GuestWindowId> {
        let window = self.snapshot().target_window;
        (window != 0).then_some(GuestWindowId(window))
    }

    pub fn subscribe_frames(&self) -> SurfaceFrameReceiver {
        let snapshot = self.snapshot();
        let receiver = self.shared.frames.read().watch();
        receiver.mark_read();
        SurfaceFrameReceiver {
            generation: snapshot.generation,
            receiver,
        }
    }

    pub fn send_pointer_update(
        &self,
        generation: u64,
        update: SurfacePointerUpdate,
    ) -> Result<(), SurfaceError> {
        let snapshot = self.snapshot();
        self.validate_active_generation(&snapshot, generation)?;
        let width = f64::from(update.coordinate_width.max(1));
        let height = f64::from(update.coordinate_height.max(1));
        let input = self
            .shared
            .input
            .upgrade()
            .ok_or(SurfaceError::Unavailable)?;
        input
            .send_input(GuestInput::Host(HostInputEvent::Pointer(
                HostPointerInput {
                    surface_id: snapshot.protocol_surface_id,
                    target_window: snapshot.target_window,
                    source: update.source as u8,
                    phase: update.phase as u8,
                    pointer_id: update.pointer_id,
                    x: update.x,
                    y: update.y,
                    coordinate_width: update.coordinate_width,
                    coordinate_height: update.coordinate_height,
                    button: update.button,
                    position: [f64::from(update.x) / width, f64::from(update.y) / height],
                    delta: [0.0; 2],
                    buttons: update.buttons,
                    wheel_horizontal: update.wheel_horizontal,
                    wheel_vertical: update.wheel_vertical,
                    timestamp_ms: update.timestamp,
                },
            )))
            .map_err(SurfaceError::Io)?;
        if update.wheel_horizontal != 0 || update.wheel_vertical != 0 {
            input
                .send_input(GuestInput::Host(HostInputEvent::Wheel {
                    horizontal: update.wheel_horizontal,
                    vertical: update.wheel_vertical,
                }))
                .map_err(SurfaceError::Io)?;
        }
        Ok(())
    }

    pub fn send_hotkey(&self, chord: &HotkeyChord) -> Result<(), SurfaceError> {
        let snapshot = self.snapshot();
        self.validate_active_generation(&snapshot, snapshot.generation)?;
        let input = self
            .shared
            .input
            .upgrade()
            .ok_or(SurfaceError::Unavailable)?;
        input
            .send_input(GuestInput::Hotkey {
                window: GuestWindowId(snapshot.target_window),
                chord: chord.clone(),
            })
            .map_err(SurfaceError::Io)
    }

    pub(crate) fn snapshot(&self) -> SurfaceSnapshot {
        self.shared.snapshot.read().clone()
    }

    fn validate_active_generation(
        &self,
        snapshot: &SurfaceSnapshot,
        generation: u64,
    ) -> Result<(), SurfaceError> {
        if !snapshot.active || snapshot.target_window == 0 {
            return Err(SurfaceError::Unavailable);
        }
        if snapshot.generation != generation {
            return Err(SurfaceError::StaleGeneration);
        }
        Ok(())
    }
}

#[derive(Debug)]
pub enum SurfaceError {
    Unavailable,
    StaleGeneration,
    Io(io::Error),
}

impl fmt::Display for SurfaceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => formatter.write_str("tracked surface is unavailable"),
            Self::StaleGeneration => formatter.write_str("tracked surface generation is stale"),
            Self::Io(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for SurfaceError {}

pub enum SurfaceEvent {
    Offered(SurfaceOffer),
    Removed {
        id: TrackedSurfaceId,
        connection: u64,
    },
}

pub struct SurfaceOffer {
    pub(crate) offer: u64,
    pub(crate) connection: u64,
    pub(crate) stream: StreamReady,
    pub(crate) surface: TrackedSurfaceHandle,
    pub(crate) replacing: Option<u64>,
    pub(crate) manager: Weak<SurfaceManager>,
    pub(crate) resolved: bool,
}

impl SurfaceOffer {
    #[cfg(target_os = "macos")]
    pub fn metal_resources(&self) -> Option<polymer_ipc::xpc::MetalResources> {
        self.manager
            .upgrade()?
            .router()?
            .metal_resources(self.connection)
    }

    #[cfg(windows)]
    pub fn win32_resources(&self) -> Option<Arc<polymer_ipc::Win32Resources>> {
        self.manager
            .upgrade()?
            .router()?
            .win32_resources(self.connection)
    }

    #[cfg(target_os = "linux")]
    pub fn fd_resources(&self) -> Option<Arc<polymer_ipc::FdResources>> {
        self.manager
            .upgrade()?
            .router()?
            .fd_resources(self.connection)
    }

    #[cfg(target_os = "android")]
    pub fn image_stream(&self) -> Option<Arc<polymer_consumer_android::ImageStream>> {
        self.manager
            .upgrade()?
            .router()?
            .image_stream(self.connection)
    }

    pub const fn id(&self) -> TrackedSurfaceId {
        self.surface.id()
    }

    pub fn backend(&self) -> GraphicsHook {
        self.stream.hook
    }

    pub const fn connection_id(&self) -> u64 {
        self.connection
    }

    pub const fn replaced_connection_id(&self) -> Option<u64> {
        self.replacing
    }

    pub const fn stream(&self) -> &StreamReady {
        &self.stream
    }

    pub fn surface(&self) -> &TrackedSurfaceHandle {
        &self.surface
    }

    pub fn accept(mut self) -> Result<TrackedSurfaceHandle, SurfaceError> {
        let Some(manager) = self.manager.upgrade() else {
            return Err(SurfaceError::Unavailable);
        };
        manager.resolve_offer(self.offer, true)?;
        self.resolved = true;
        Ok(self.surface.clone())
    }

    pub fn reject(mut self) {
        if let Some(manager) = self.manager.upgrade() {
            let _ = manager.resolve_offer(self.offer, false);
        }
        self.resolved = true;
    }
}

impl Drop for SurfaceOffer {
    fn drop(&mut self) {
        if !self.resolved
            && let Some(manager) = self.manager.upgrade()
        {
            let _ = manager.resolve_offer(self.offer, false);
        }
    }
}
