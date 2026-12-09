mod reader;

use objc2::{rc::Retained, runtime::AnyObject};
use objc2_core_video::CVPixelBufferGetIOSurface;
use objc2_quartz_core::CALayer;
use parking_lot::Mutex;
use polymer_composition::{PlaybackClock, VideoControl, VideoEvent, VideoSink, VideoSource};
use reader::{MediaReader, PixelBuffer, VideoFrame};
use std::{
    error::Error,
    sync::{
        Arc,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

const IDLE_WAIT: Duration = Duration::from_millis(100);
const FRAME_WAIT: Duration = Duration::from_millis(10);
const AUDIO_LEAD: Duration = Duration::from_millis(200);
const POSITION_PERIOD: Duration = Duration::from_millis(250);

type Wake = Arc<dyn Fn() + Send + Sync>;

/// A shell video decoded off the main thread and shown as layer contents.
pub(crate) struct VideoSurface {
    pub layer: Retained<CALayer>,
    latest: Arc<Mutex<Option<PixelBuffer>>>,
    shown: [Option<PixelBuffer>; 2],
    controls: Sender<VideoControl>,
}

impl VideoSurface {
    pub fn spawn(
        id: u64,
        source: VideoSource,
        sink: VideoSink,
        wake: Wake,
    ) -> Result<Self, Box<dyn Error>> {
        let latest = Arc::new(Mutex::new(None));
        let (controls, receiver) = mpsc::channel();
        let published = latest.clone();
        thread::Builder::new()
            .name(format!("polymer-video-{id}"))
            .spawn(move || {
                let events = sink.events.clone();
                let result =
                    VideoSession::open(&source, sink, published, wake).and_then(|mut session| {
                        drop(source);
                        session.run(&receiver)
                    });
                if let Err(error) = result {
                    tracing::warn!(%error, "polymer: playing shell video {id} failed");
                    events(VideoEvent::Failed(error.to_string()));
                }
            })?;
        Ok(Self {
            layer: CALayer::new(),
            latest,
            shown: [None, None],
            controls,
        })
    }

    pub fn control(&self, control: VideoControl) {
        let _ = self.controls.send(control);
    }

    pub fn pending(&self) -> bool {
        self.latest.lock().is_some()
    }

    pub fn present(&mut self) -> bool {
        let Some(frame) = self.latest.lock().take() else {
            return false;
        };
        let Some(surface) = CVPixelBufferGetIOSurface(Some(&frame.0)) else {
            return false;
        };
        let contents: &AnyObject = unsafe { &*(&raw const *surface).cast() };
        unsafe { self.layer.setContents(Some(contents)) };
        self.shown.swap(0, 1);
        self.shown[0] = Some(frame);
        true
    }
}

impl Drop for VideoSurface {
    fn drop(&mut self) {
        self.layer.removeFromSuperlayer();
    }
}

struct VideoSession {
    reader: MediaReader,
    sink: VideoSink,
    latest: Arc<Mutex<Option<PixelBuffer>>>,
    wake: Wake,
    clock: PlaybackClock,
    looping: bool,
    ended: bool,
    floor: Duration,
    pending: Option<VideoFrame>,
    video_done: bool,
    audio_done: bool,
    audio_until: Duration,
    audio_fresh: bool,
    presented: bool,
    reported: Instant,
}

impl VideoSession {
    fn open(
        source: &VideoSource,
        sink: VideoSink,
        latest: Arc<Mutex<Option<PixelBuffer>>>,
        wake: Wake,
    ) -> Result<Self, Box<dyn Error>> {
        let reader = MediaReader::open(source)?;
        (sink.events)(VideoEvent::Ready {
            duration: reader.duration,
            width: reader.width,
            height: reader.height,
        });
        Ok(Self {
            audio_done: reader.audio.is_none(),
            reader,
            sink,
            latest,
            wake,
            clock: PlaybackClock::default(),
            looping: false,
            ended: false,
            floor: Duration::ZERO,
            pending: None,
            video_done: false,
            audio_until: Duration::ZERO,
            audio_fresh: true,
            presented: false,
            reported: Instant::now(),
        })
    }

    fn run(&mut self, controls: &Receiver<VideoControl>) -> Result<(), Box<dyn Error>> {
        loop {
            self.advance()?;
            match controls.recv_timeout(self.wait()) {
                Ok(control) => self.apply(control)?,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        }
    }

    fn wait(&self) -> Duration {
        match &self.pending {
            Some(frame) if self.clock.playing() => {
                frame.time.saturating_sub(self.clock.now()).min(FRAME_WAIT)
            }
            None if self.clock.playing() => FRAME_WAIT,
            _ => IDLE_WAIT,
        }
    }

    fn apply(&mut self, control: VideoControl) -> Result<(), Box<dyn Error>> {
        match control {
            VideoControl::Play if !self.clock.playing() => {
                if self.ended {
                    self.seek(Duration::ZERO)?;
                }
                self.clock.play();
                self.resume_audio();
            }
            VideoControl::Pause if self.clock.playing() => {
                self.clock.pause();
                self.sink.audio.pause(true);
            }
            VideoControl::Seek(position) => {
                self.seek(position)?;
                (self.sink.events)(VideoEvent::Seeked);
            }
            VideoControl::Loop(looping) => self.looping = looping,
            VideoControl::Play | VideoControl::Pause => {}
        }
        Ok(())
    }

    fn resume_audio(&mut self) {
        let Some(format) = self.reader.audio else {
            return;
        };
        if std::mem::take(&mut self.audio_fresh) {
            self.sink.audio.reset(format.sample_rate, format.channels);
        } else {
            self.sink.audio.pause(false);
        }
    }

    fn seek(&mut self, position: Duration) -> Result<(), Box<dyn Error>> {
        let position = self
            .reader
            .duration
            .map_or(position, |duration| position.min(duration));
        self.reader.seek(position)?;
        self.clock.set(position);
        self.floor = position;
        self.pending = None;
        self.ended = false;
        self.presented = false;
        self.video_done = false;
        self.audio_done = self.reader.audio.is_none();
        self.audio_until = position;
        self.audio_fresh = true;
        if self.clock.playing() {
            self.resume_audio();
        }
        Ok(())
    }

    fn advance(&mut self) -> Result<(), Box<dyn Error>> {
        let now = self.clock.now();
        if self.clock.playing() {
            self.feed_audio(now)?;
        }
        if self.pending.is_none() && !self.video_done {
            self.pending = self.next_frame()?;
        }
        if self.clock.playing() && self.presented {
            self.skip_late(now)?;
        }
        if let Some(frame) = self
            .pending
            .take_if(|frame| !self.presented || frame.time <= now)
        {
            *self.latest.lock() = Some(frame.buffer);
            (self.wake)();
            self.presented = true;
        }
        if self.clock.playing() {
            self.report(now)?;
        }
        Ok(())
    }

    fn read_frame(&mut self) -> Result<Option<VideoFrame>, Box<dyn Error>> {
        let frame = self.reader.read_video()?;
        self.video_done = frame.is_none();
        Ok(frame)
    }

    fn next_frame(&mut self) -> Result<Option<VideoFrame>, Box<dyn Error>> {
        while let Some(frame) = self.read_frame()? {
            if frame.end > self.floor || frame.end == frame.time {
                return Ok(Some(frame));
            }
        }
        Ok(None)
    }

    fn skip_late(&mut self, now: Duration) -> Result<(), Box<dyn Error>> {
        while self
            .pending
            .as_ref()
            .is_some_and(|frame| frame.end > frame.time && frame.end <= now)
        {
            let Some(frame) = self.read_frame()? else {
                break;
            };
            self.pending = Some(frame);
        }
        Ok(())
    }

    fn feed_audio(&mut self, now: Duration) -> Result<(), Box<dyn Error>> {
        let Some(format) = self.reader.audio else {
            return Ok(());
        };
        while !self.audio_done && self.audio_until <= now + AUDIO_LEAD {
            let Some((time, samples)) = self.reader.read_audio()? else {
                self.audio_done = true;
                break;
            };
            let end = time + format.duration(samples.len());
            if end > self.floor {
                self.sink.audio.push(samples);
            }
            self.audio_until = self.audio_until.max(end);
        }
        Ok(())
    }

    fn report(&mut self, now: Duration) -> Result<(), Box<dyn Error>> {
        let finished = self.video_done
            && self.pending.is_none()
            && (self.audio_done && self.audio_until <= now);
        if finished && self.looping {
            self.seek(Duration::ZERO)?;
            (self.sink.events)(VideoEvent::Position(Duration::ZERO));
        } else if finished {
            self.clock.pause();
            self.ended = true;
            (self.sink.events)(VideoEvent::Ended);
        } else if self.reported.elapsed() >= POSITION_PERIOD {
            self.reported = Instant::now();
            (self.sink.events)(VideoEvent::Position(now));
        }
        Ok(())
    }
}
