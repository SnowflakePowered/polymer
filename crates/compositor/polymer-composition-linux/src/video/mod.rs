mod frames;
mod reader;
mod textures;

use frames::VideoFrames;
use polymer_composition::{
    MediaReader, VideoControl, VideoEvent, VideoSession, VideoSink, VideoSource,
};
use reader::GstReader;
use std::{
    error::Error,
    sync::{
        Arc,
        mpsc::{self, Sender},
    },
    thread,
};
pub(crate) use textures::VideoTextures;

pub(crate) type Wake = Arc<dyn Fn() + Send + Sync>;

/// A shell video decoded on its own thread into frames the shell rasterizer
/// draws like an image.
pub(crate) struct VideoSurface {
    controls: Sender<VideoControl>,
}

impl VideoSurface {
    pub fn spawn(id: u64, source: VideoSource, sink: VideoSink) -> Result<Self, Box<dyn Error>> {
        let (controls, receiver) = mpsc::channel();
        thread::Builder::new()
            .name(format!("polymer-video-{id}"))
            .spawn(move || {
                let events = sink.events.clone();
                let result = GstReader::open(&source).and_then(|reader| {
                    drop(source);
                    let (width, height) = reader.extent();
                    let frames = VideoFrames::open(id, width, height);
                    let published = frames.clone();
                    let presented = sink.events.clone();
                    let publish = Box::new(move |sample| {
                        published.present(sample);
                        presented(VideoEvent::Frame);
                        Ok(())
                    });
                    let result = VideoSession::new(reader, sink, publish).run(&receiver);
                    VideoFrames::close(id, &frames);
                    result
                });
                if let Err(error) = result {
                    tracing::warn!(%error, "polymer: playing shell video {id} failed");
                    events(VideoEvent::Failed(error.to_string()));
                }
            })?;
        Ok(Self { controls })
    }

    pub fn control(&self, control: VideoControl) {
        let _ = self.controls.send(control);
    }
}
