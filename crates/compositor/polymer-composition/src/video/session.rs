use super::{PlaybackClock, VideoControl, VideoEvent, VideoSink};
use std::{
    error::Error,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

const IDLE_WAIT: Duration = Duration::from_millis(100);
const FRAME_WAIT: Duration = Duration::from_millis(10);
const AUDIO_LEAD: Duration = Duration::from_millis(200);
const POSITION_PERIOD: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug)]
pub struct AudioFormat {
    pub sample_rate: u32,
    pub channels: u16,
}

impl AudioFormat {
    pub fn duration(self, samples: usize) -> Duration {
        let frames = samples as u64 / u64::from(self.channels.max(1));
        Duration::from_nanos(frames * 1_000_000_000 / u64::from(self.sample_rate.max(1)))
    }
}

pub struct AudioChunk {
    pub time: Duration,
    pub samples: Vec<f32>,
}

pub struct VideoFrame<F> {
    pub time: Duration,
    pub end: Duration,
    pub image: F,
}

/// Demuxes and decodes one media source in presentation order.
pub trait MediaReader {
    type Image;

    fn duration(&self) -> Option<Duration>;
    fn extent(&self) -> (u32, u32);
    fn audio(&self) -> Option<AudioFormat>;
    fn read_video(&mut self) -> Result<Option<VideoFrame<Self::Image>>, Box<dyn Error>>;
    fn read_audio(&mut self) -> Result<Option<AudioChunk>, Box<dyn Error>>;
    fn seek(&mut self, position: Duration) -> Result<(), Box<dyn Error>>;
}

/// Paces a reader's frames against a wall clock, feeds its audio ahead of
/// the clock, and answers playback controls.
pub type Publish<I> = Box<dyn FnMut(I) -> Result<(), Box<dyn Error>> + Send>;

pub struct VideoSession<R: MediaReader> {
    reader: R,
    sink: VideoSink,
    publish: Publish<R::Image>,
    clock: PlaybackClock,
    looping: bool,
    ended: bool,
    floor: Duration,
    pending: Option<VideoFrame<R::Image>>,
    video_done: bool,
    audio_done: bool,
    audio_until: Duration,
    audio_fresh: bool,
    presented: bool,
    reported: Instant,
}

impl<R: MediaReader> VideoSession<R> {
    pub fn new(reader: R, sink: VideoSink, publish: Publish<R::Image>) -> Self {
        let (width, height) = reader.extent();
        (sink.events)(VideoEvent::Ready {
            duration: reader.duration(),
            width,
            height,
        });
        Self {
            audio_done: reader.audio().is_none(),
            reader,
            sink,
            publish,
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
        }
    }

    pub fn run(&mut self, controls: &Receiver<VideoControl>) -> Result<(), Box<dyn Error>> {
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
        let Some(format) = self.reader.audio() else {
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
            .duration()
            .map_or(position, |duration| position.min(duration));
        self.reader.seek(position)?;
        self.clock.set(position);
        self.floor = position;
        self.pending = None;
        self.ended = false;
        self.presented = false;
        self.video_done = false;
        self.audio_done = self.reader.audio().is_none();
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
            (self.publish)(frame.image)?;
            self.presented = true;
        }
        if self.clock.playing() {
            self.report(now)?;
        }
        Ok(())
    }

    fn read_frame(&mut self) -> Result<Option<VideoFrame<R::Image>>, Box<dyn Error>> {
        let frame = self.reader.read_video()?;
        self.video_done = frame.is_none();
        Ok(frame)
    }

    fn next_frame(&mut self) -> Result<Option<VideoFrame<R::Image>>, Box<dyn Error>> {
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
        let Some(format) = self.reader.audio() else {
            return Ok(());
        };
        while !self.audio_done && self.audio_until <= now + AUDIO_LEAD {
            let Some(AudioChunk { time, samples }) = self.reader.read_audio()? else {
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
