mod reader;
mod ring;

use super::group::{GroupEvents, GroupFeed, SurfaceGroup};
use polymer_composition::{VideoControl, VideoEvent, VideoSession, VideoSink, VideoSource};
use polymer_renderer_d3d12::D3d12Compositor;
use reader::{DecodedFrame, SourceReader, VideoFormat};
use ring::FrameRing;
use std::{
    error::Error,
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};
use windows::{
    Win32::{
        Graphics::{Direct3D11::ID3D11Device, Direct3D12::ID3D12Device},
        Media::MediaFoundation::{MF_VERSION, MFSTARTUP_NOSOCKET, MFShutdown, MFStartup},
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
    },
    core::IUnknown,
};

/// A video decoded on its own thread and presented alone by a surface group,
/// which places, rounds and shades it like a captured stream.
pub(crate) struct VideoSurface {
    controls: Sender<VideoControl>,
    group: SurfaceGroup,
}

impl VideoSurface {
    pub fn spawn(
        id: u64,
        compositor: D3d12Compositor,
        events: GroupEvents,
        source: VideoSource,
        sink: VideoSink,
    ) -> Result<Self, Box<dyn Error>> {
        let device = compositor.d3d12_device().clone();
        let group = SurfaceGroup::spawn(id, compositor, events, &[])?;
        let feed = group.feed();
        let (controls, receiver) = mpsc::channel();
        thread::Builder::new()
            .name(format!("polymer-video-{id}"))
            .spawn(move || {
                let events = sink.events.clone();
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    let _ = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET);
                }
                let result = Presenter::play(id, device, feed, source, sink, &receiver);
                if let Err(error) = result {
                    tracing::warn!(%error, "polymer: playing shell video {id} failed");
                    events(VideoEvent::Failed(error.to_string()));
                }
                unsafe {
                    let _ = MFShutdown();
                    CoUninitialize();
                }
            })?;
        Ok(Self { controls, group })
    }

    pub fn content(&self) -> IUnknown {
        self.group.content()
    }

    pub(super) const fn presenter(&self) -> &SurfaceGroup {
        &self.group
    }

    pub fn control(&self, control: VideoControl) {
        let _ = self.controls.send(control);
    }
}

/// Publishes decoded frames into the video's surface group, rebuilding the
/// frame ring whenever the decoder changes format.
struct Presenter {
    id: u64,
    device: ID3D12Device,
    decoder: ID3D11Device,
    feed: GroupFeed,
    ring: FrameRing,
    format: VideoFormat,
    duration: Option<Duration>,
    events: Arc<dyn Fn(VideoEvent) + Send + Sync>,
}

impl Presenter {
    fn play(
        id: u64,
        device: ID3D12Device,
        feed: GroupFeed,
        source: VideoSource,
        sink: VideoSink,
        controls: &Receiver<VideoControl>,
    ) -> Result<(), Box<dyn Error>> {
        let reader = SourceReader::open(&device, &source)?;
        drop(source);
        let ring = Self::attach(id, &device, &reader.device, &feed, &reader.video)?;
        let mut presenter = Self {
            id,
            device,
            decoder: reader.device.clone(),
            feed,
            ring,
            format: reader.video,
            duration: reader.duration,
            events: sink.events.clone(),
        };
        let publish = Box::new(move |frame| presenter.present(&frame));
        VideoSession::new(reader, sink, publish).run(controls)
    }

    fn attach(
        id: u64,
        device: &ID3D12Device,
        decoder: &ID3D11Device,
        feed: &GroupFeed,
        format: &VideoFormat,
    ) -> Result<FrameRing, Box<dyn Error>> {
        let (ring, stream) = FrameRing::new(device, decoder, format)?;
        feed.import(
            id,
            id,
            Box::new(move |compositor| compositor.import_local_stream(id, stream)),
        )?;
        Ok(ring)
    }

    fn present(&mut self, frame: &DecodedFrame) -> Result<(), Box<dyn Error>> {
        if frame.format != self.format {
            self.ring = Self::attach(
                self.id,
                &self.device,
                &self.decoder,
                &self.feed,
                &frame.format,
            )?;
            self.format = frame.format;
            (self.events)(VideoEvent::Ready {
                duration: self.duration,
                width: frame.format.width,
                height: frame.format.height,
            });
        }
        if let Some(ready) = self.ring.publish(frame)? {
            self.feed.latest(self.id, ready);
        }
        Ok(())
    }
}
