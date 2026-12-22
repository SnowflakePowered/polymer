mod frames;
mod reader;
mod ring;

pub(crate) use frames::VideoFrames;
use polymer_composition::{
    VideoClaim, VideoControl, VideoEvent, VideoSession, VideoSink, VideoSource,
};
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
    core::{IUnknown, Interface},
};

/// A video decoded on its own thread into frames the shell rasterizer draws
/// like an image.
pub(crate) struct VideoSurface {
    controls: Sender<VideoControl>,
}

impl VideoSurface {
    pub fn spawn(
        id: u64,
        device: ID3D12Device,
        source: VideoSource,
        sink: VideoSink,
    ) -> Result<Self, Box<dyn Error>> {
        let (controls, receiver) = mpsc::channel();
        let claim = Arc::new(VideoClaim::new(id));
        thread::Builder::new()
            .name(format!("polymer-video-{id}"))
            .spawn(move || {
                let events = sink.events.clone();
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    let _ = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET);
                }
                let result = Presenter::play(&claim, id, device, source, sink, &receiver);
                if let Err(error) = result {
                    tracing::warn!(%error, "polymer: playing shell video {id} failed");
                    claim.register(|| events(VideoEvent::Failed(error.to_string())));
                }
                unsafe {
                    let _ = MFShutdown();
                    CoUninitialize();
                }
            })?;
        Ok(Self { controls })
    }

    pub fn control(&self, control: VideoControl) {
        let _ = self.controls.send(control);
    }
}

/// Publishes decoded frames to the shell rasterizer, rebuilding the frame
/// ring whenever the decoder changes format.
struct Presenter {
    claim: Arc<VideoClaim>,
    id: u64,
    device: ID3D12Device,
    decoder: ID3D11Device,
    frames: Arc<VideoFrames>,
    ring: FrameRing,
    format: VideoFormat,
    duration: Option<Duration>,
    events: Arc<dyn Fn(VideoEvent) + Send + Sync>,
}

impl Presenter {
    fn play(
        claim: &Arc<VideoClaim>,
        id: u64,
        device: ID3D12Device,
        source: VideoSource,
        sink: VideoSink,
        controls: &Receiver<VideoControl>,
    ) -> Result<(), Box<dyn Error>> {
        let reader = SourceReader::open(&device, &source)?;
        drop(source);
        let (ring, frames) = Self::attach(claim, id, &device, &reader.device, &reader.video)?;
        let mut presenter = Self {
            claim: claim.clone(),
            id,
            device,
            decoder: reader.device.clone(),
            frames,
            ring,
            format: reader.video,
            duration: reader.duration,
            events: sink.events.clone(),
        };
        let publish = Box::new(move |frame| presenter.present(&frame));
        VideoSession::new(reader, sink, publish).run(controls)
    }

    fn attach(
        claim: &VideoClaim,
        id: u64,
        device: &ID3D12Device,
        decoder: &ID3D11Device,
        format: &VideoFormat,
    ) -> Result<(FrameRing, Arc<VideoFrames>), Box<dyn Error>> {
        let (ring, stream) = FrameRing::new(device, decoder, format)?;
        let identity = device.cast::<IUnknown>()?.as_raw() as usize;
        let frames = VideoFrames::open(claim, id, identity, stream, format.width, format.height)
            .ok_or("the video was opened again")?;
        Ok((ring, frames))
    }

    fn present(&mut self, frame: &DecodedFrame) -> Result<(), Box<dyn Error>> {
        if frame.format != self.format {
            VideoFrames::close(self.id, &self.frames);
            (self.ring, self.frames) = Self::attach(
                &self.claim,
                self.id,
                &self.device,
                &self.decoder,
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
            self.frames.present(ready);
            (self.events)(VideoEvent::Frame);
        }
        Ok(())
    }
}

impl Drop for Presenter {
    fn drop(&mut self) {
        VideoFrames::close(self.id, &self.frames);
    }
}
