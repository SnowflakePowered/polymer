mod claim;
mod session;

pub use claim::VideoClaim;
use dashmap::DashMap;
use peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};
pub use session::{AudioChunk, AudioFormat, MediaReader, Publish, VideoFrame, VideoSession};
use std::{
    path::PathBuf,
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};

static IMAGES: LazyLock<DashMap<u64, u64>> = LazyLock::new(DashMap::new);
static SIZES: LazyLock<DashMap<u64, (u32, u32)>> = LazyLock::new(DashMap::new);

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
    Frame,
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

/// Placeholder images that the shell rasterizer replaces with the latest
/// frame of a decoded video, and the sizes of the videos they show.
pub struct VideoImages;

impl VideoImages {
    pub fn placeholder(video: u64, width: u32, height: u32) -> ImageData {
        let image = ImageData {
            data: Blob::new(Arc::new(vec![0; width as usize * height as usize * 4])),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::AlphaPremultiplied,
            width,
            height,
        };
        IMAGES.insert(image.data.id(), video);
        image
    }

    pub fn release(image: &ImageData) {
        IMAGES.remove(&image.data.id());
    }

    pub fn video(image: &ImageData) -> Option<u64> {
        IMAGES.get(&image.data.id()).map(|video| *video)
    }

    /// Records the frame size of `video` while it is open.
    pub fn resize(video: u64, size: Option<(u32, u32)>) {
        match size {
            Some(size) => SIZES.insert(video, size),
            None => SIZES.remove(&video).map(|(_, size)| size),
        };
    }

    pub fn size(video: u64) -> Option<(u32, u32)> {
        SIZES.get(&video).map(|size| *size)
    }
}
