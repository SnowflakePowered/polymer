mod reader;

use crate::gpu::Gpu;
use gstreamer as gst;
use gstreamer_video::prelude::*;
use parking_lot::Mutex;
use polymer_composition::{VideoControl, VideoEvent, VideoSession, VideoSink, VideoSource};
use reader::GstReader;
use std::{
    error::Error,
    sync::{
        Arc,
        mpsc::{self, Sender},
    },
    thread,
};
use vello::wgpu;

pub(crate) type Wake = Arc<dyn Fn() + Send + Sync>;

/// A shell video decoded on its own thread. The compositor uploads its newest
/// frame before each composite and draws it like a captured stream.
pub(crate) struct VideoSurface {
    latest: Arc<Mutex<Option<gst::Sample>>>,
    controls: Sender<VideoControl>,
    texture: Option<(wgpu::Texture, wgpu::BindGroup)>,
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
                let result = GstReader::open(&source).and_then(|reader| {
                    drop(source);
                    let publish = Box::new(move |sample| {
                        *published.lock() = Some(sample);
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
            latest,
            controls,
            texture: None,
        })
    }

    pub fn control(&self, control: VideoControl) {
        let _ = self.controls.send(control);
    }

    pub fn pending(&self) -> bool {
        self.latest.lock().is_some()
    }

    pub fn bind(&self) -> Option<&wgpu::BindGroup> {
        self.texture.as_ref().map(|(_, bind)| bind)
    }

    /// Copies the newest decoded frame into the texture the composite samples.
    pub fn upload(&mut self, gpu: &Gpu) -> Result<(), Box<dyn Error>> {
        let Some(sample) = self.latest.lock().take() else {
            return Ok(());
        };
        let caps = sample.caps().ok_or("the frame carried no format")?;
        let info = gstreamer_video::VideoInfo::from_caps(caps)?;
        let buffer = sample.buffer_owned().ok_or("the frame carried no image")?;
        let frame = gstreamer_video::VideoFrame::from_buffer_readable(buffer, &info)
            .map_err(|_| "the frame could not be mapped")?;
        let size = wgpu::Extent3d {
            width: info.width(),
            height: info.height(),
            depth_or_array_layers: 1,
        };
        if self
            .texture
            .as_ref()
            .is_none_or(|(texture, _)| texture.size() != size)
        {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("polymer shell video"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let bind = gpu.bind(&texture, &gpu.linear);
            self.texture = Some((texture, bind));
        }
        let Some((texture, _)) = &self.texture else {
            return Ok(());
        };
        gpu.queue.write_texture(
            texture.as_image_copy(),
            frame.plane_data(0)?,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(u32::try_from(frame.plane_stride()[0])?),
                rows_per_image: Some(info.height()),
            },
            size,
        );
        Ok(())
    }
}
