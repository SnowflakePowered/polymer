mod reader;

use objc2::{rc::Retained, runtime::AnyObject};
use objc2_core_video::CVPixelBufferGetIOSurface;
use objc2_quartz_core::CALayer;
use parking_lot::Mutex;
use polymer_composition::{VideoControl, VideoEvent, VideoSession, VideoSink, VideoSource};
use reader::{AssetReader, PixelBuffer};
use std::{
    error::Error,
    sync::{
        Arc,
        mpsc::{self, Sender},
    },
    thread,
};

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
                let result = AssetReader::open(&source).and_then(|reader| {
                    drop(source);
                    let publish = Box::new(move |frame| {
                        *published.lock() = Some(frame);
                        wake();
                        Ok(())
                    });
                    VideoSession::new(reader, sink, publish).run(&receiver)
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
