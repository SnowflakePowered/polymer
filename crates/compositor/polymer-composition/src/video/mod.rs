mod session;

pub use session::{AudioChunk, AudioFormat, MediaReader, Publish, VideoFrame, VideoSession};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug)]
pub enum VideoControl {
    Play,
    Pause,
    Seek(Duration),
    Loop(bool),
}

#[derive(Clone, Debug)]
pub enum VideoEvent {
    Ready {
        duration: Option<Duration>,
        width: u32,
        height: u32,
    },
    Position(Duration),
    Seeked,
    Ended,
    Failed(String),
}

pub trait VideoAudio: Send {
    fn reset(&mut self, sample_rate: u32, channels: u16);
    fn push(&mut self, samples: Vec<f32>);
    fn pause(&mut self, paused: bool);
}

pub struct VideoSink {
    pub events: Arc<dyn Fn(VideoEvent) + Send + Sync>,
    pub audio: Box<dyn VideoAudio>,
}

pub enum VideoSource {
    Memory(Box<dyn AsRef<[u8]> + Send>),
    File(PathBuf),
}

/// Media time that runs from a wall-clock start while playing.
#[derive(Default)]
pub struct PlaybackClock {
    started: Option<Instant>,
    offset: Duration,
}

impl PlaybackClock {
    pub fn playing(&self) -> bool {
        self.started.is_some()
    }

    pub fn now(&self) -> Duration {
        self.offset
            + self
                .started
                .map_or(Duration::ZERO, |started| started.elapsed())
    }

    pub fn play(&mut self) {
        self.started.get_or_insert_with(Instant::now);
    }

    pub fn pause(&mut self) {
        self.offset = self.now();
        self.started = None;
    }

    pub fn set(&mut self, position: Duration) {
        self.offset = position;
        self.started = self.started.map(|_| Instant::now());
    }
}
