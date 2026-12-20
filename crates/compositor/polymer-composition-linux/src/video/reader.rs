use gstreamer::{self as gst, prelude::*};
use gstreamer_app::AppSink;
use parking_lot::Mutex;
use polymer_composition::{AudioChunk, AudioFormat, MediaReader, VideoFrame, VideoSource};
use rustix::fs::{MemfdFlags, memfd_create};
use std::{
    error::Error, fs::File, io::Write, os::fd::AsRawFd, path::PathBuf, sync::Arc, time::Duration,
};

const PREROLL: gst::ClockTime = gst::ClockTime::from_seconds(10);

#[derive(Default)]
struct Sinks {
    video: Option<AppSink>,
    audio: Option<AppSink>,
}

impl Sinks {
    fn branch(pipeline: &gst::Pipeline, pad: &gst::Pad, sinks: &Mutex<Self>) {
        let Some(caps) = pad.current_caps() else {
            return;
        };
        let Some(kind) = caps
            .structure(0)
            .map(|structure| structure.name().to_string())
        else {
            return;
        };
        let mut sinks = sinks.lock();
        let (slot, converters, output) = if kind.starts_with("video/") {
            (
                &mut sinks.video,
                &["videoconvert"][..],
                gst::Caps::builder("video/x-raw")
                    .field("format", "RGBA")
                    .build(),
            )
        } else if kind.starts_with("audio/") {
            (
                &mut sinks.audio,
                &["audioconvert", "audioresample"][..],
                gst::Caps::builder("audio/x-raw")
                    .field("format", "F32LE")
                    .field("layout", "interleaved")
                    .build(),
            )
        } else {
            return;
        };
        if slot.is_some() {
            return;
        }
        match Self::link(pipeline, pad, converters, output) {
            Ok(sink) => *slot = Some(sink),
            Err(error) => tracing::warn!(%error, "polymer: could not decode a {kind} stream"),
        }
    }

    fn link(
        pipeline: &gst::Pipeline,
        pad: &gst::Pad,
        converters: &[&str],
        caps: gst::Caps,
    ) -> Result<AppSink, Box<dyn Error>> {
        let sink = AppSink::builder().caps(&caps).sync(false).build();
        let mut chain = converters
            .iter()
            .map(|name| gst::ElementFactory::make(name).build())
            .collect::<Result<Vec<_>, _>>()?;
        chain.push(sink.clone().upcast());
        pipeline.add_many(&chain)?;
        gst::Element::link_many(&chain)?;
        for element in &chain {
            element.sync_state_with_parent()?;
        }
        pad.link(
            &chain[0]
                .static_pad("sink")
                .ok_or("the converter has no sink pad")?,
        )?;
        Ok(sink)
    }
}

/// Decodes a shell video with GStreamer into RGBA frames and interleaved
/// float audio.
pub(super) struct GstReader {
    pipeline: gst::Pipeline,
    video: AppSink,
    audio: Option<(AppSink, AudioFormat)>,
    extent: (u32, u32),
    duration: Option<Duration>,
    _memory: Option<File>,
}

impl GstReader {
    pub fn open(source: &VideoSource) -> Result<Self, Box<dyn Error>> {
        gst::init()?;
        let (location, memory) = match source {
            VideoSource::File(path) => (path.clone(), None),
            VideoSource::Memory(bytes) => {
                let mut file = File::from(memfd_create("polymer-video", MemfdFlags::CLOEXEC)?);
                file.write_all((**bytes).as_ref())?;
                let location = PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()));
                (location, Some(file))
            }
        };
        let pipeline = gst::Pipeline::new();
        let source = gst::ElementFactory::make("filesrc")
            .property("location", location.to_string_lossy().as_ref())
            .build()?;
        let decode = gst::ElementFactory::make("decodebin").build()?;
        pipeline.add_many([&source, &decode])?;
        source.link(&decode)?;
        let sinks = Arc::new(Mutex::new(Sinks::default()));
        let weak = pipeline.downgrade();
        let linked = sinks.clone();
        decode.connect_pad_added(move |_, pad| {
            if let Some(pipeline) = weak.upgrade() {
                Sinks::branch(&pipeline, pad, &linked);
            }
        });
        let mut reader = Self::preroll(pipeline, &sinks)?;
        reader._memory = memory;
        reader.pipeline.set_state(gst::State::Playing)?;
        Ok(reader)
    }

    fn preroll(pipeline: gst::Pipeline, sinks: &Mutex<Sinks>) -> Result<Self, Box<dyn Error>> {
        let prerolled = pipeline
            .set_state(gst::State::Paused)
            .and_then(|_| pipeline.state(PREROLL).0);
        if prerolled.is_err() {
            let failure = Self::failure(&pipeline);
            let _ = pipeline.set_state(gst::State::Null);
            return Err(failure);
        }
        let Sinks { video, audio } = std::mem::take(&mut *sinks.lock());
        let video = video.ok_or("the source has no video stream")?;
        let caps = Self::caps(&video)?;
        let info = gstreamer_video::VideoInfo::from_caps(&caps)?;
        let audio = audio
            .map(|sink| Self::caps(&sink).map(|caps| (sink, caps)))
            .transpose()?
            .and_then(|(sink, caps)| {
                let structure = caps.structure(0)?;
                let format = AudioFormat {
                    sample_rate: u32::try_from(structure.get::<i32>("rate").ok()?).ok()?,
                    channels: u16::try_from(structure.get::<i32>("channels").ok()?).ok()?,
                };
                Some((sink, format))
            });
        Ok(Self {
            duration: pipeline
                .query_duration::<gst::ClockTime>()
                .map(|duration| Duration::from_nanos(duration.nseconds())),
            pipeline,
            video,
            audio,
            extent: (info.width(), info.height()),
            _memory: None,
        })
    }

    fn caps(sink: &AppSink) -> Result<gst::Caps, Box<dyn Error>> {
        Ok(sink
            .static_pad("sink")
            .and_then(|pad| pad.current_caps())
            .ok_or("the stream negotiated no format")?)
    }

    fn failure(pipeline: &gst::Pipeline) -> Box<dyn Error> {
        let message = pipeline.bus().and_then(|bus| {
            bus.pop_filtered(&[gst::MessageType::Error])
                .and_then(|message| match message.view() {
                    gst::MessageView::Error(error) => Some(error.error().to_string()),
                    _ => None,
                })
        });
        message
            .unwrap_or_else(|| "the video pipeline stopped".into())
            .into()
    }

    fn pull(&self, sink: &AppSink) -> Result<Option<VideoFrame<gst::Sample>>, Box<dyn Error>> {
        let Ok(sample) = sink.pull_sample() else {
            return if sink.is_eos() {
                Ok(None)
            } else {
                Err(Self::failure(&self.pipeline))
            };
        };
        let buffer = sample
            .buffer()
            .ok_or("the decoder produced an empty sample")?;
        let pts = buffer.pts().unwrap_or(gst::ClockTime::ZERO);
        let stream = sample
            .segment()
            .and_then(|segment| segment.downcast_ref::<gst::ClockTime>())
            .and_then(|segment| segment.to_stream_time(pts))
            .unwrap_or(pts);
        let time = Duration::from_nanos(stream.nseconds());
        let end = time
            + buffer
                .duration()
                .map_or(Duration::ZERO, |d| Duration::from_nanos(d.nseconds()));
        Ok(Some(VideoFrame {
            time,
            end,
            image: sample,
        }))
    }
}

impl MediaReader for GstReader {
    type Image = gst::Sample;

    fn duration(&self) -> Option<Duration> {
        self.duration
    }

    fn extent(&self) -> (u32, u32) {
        self.extent
    }

    fn audio(&self) -> Option<AudioFormat> {
        self.audio.as_ref().map(|(_, format)| *format)
    }

    fn read_video(&mut self) -> Result<Option<VideoFrame<gst::Sample>>, Box<dyn Error>> {
        self.pull(&self.video)
    }

    fn read_audio(&mut self) -> Result<Option<AudioChunk>, Box<dyn Error>> {
        let Some((sink, _)) = &self.audio else {
            return Ok(None);
        };
        let Some(frame) = self.pull(sink)? else {
            return Ok(None);
        };
        let buffer = frame
            .image
            .buffer()
            .ok_or("the decoder produced an empty sample")?;
        let map = buffer.map_readable()?;
        let samples = map
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| f32::from_le_bytes(*bytes))
            .collect();
        Ok(Some(AudioChunk {
            time: frame.time,
            samples,
        }))
    }

    fn seek(&mut self, position: Duration) -> Result<(), Box<dyn Error>> {
        self.pipeline.seek_simple(
            gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT,
            gst::ClockTime::from_nseconds(u64::try_from(position.as_nanos())?),
        )?;
        Ok(())
    }
}

impl Drop for GstReader {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}
