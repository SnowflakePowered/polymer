mod reader;
mod texture;

use polymer_composition::{
    MediaReader, VideoClaim, VideoControl, VideoEvent, VideoImages, VideoSession, VideoSink,
    VideoSource,
};
use reader::AndroidReader;
use std::{
    collections::HashMap,
    error::Error,
    sync::{
        Arc, Mutex,
        mpsc::{self, Sender},
    },
    thread,
};
use texture::Target;
use vello::{peniko::ImageData, wgpu};

struct Player {
    controls: Sender<VideoControl>,
    pending: Arc<Mutex<Option<reader::Frame>>>,
    texture: Option<Target>,
    updated: bool,
}

#[derive(Default)]
pub(crate) struct Videos {
    players: HashMap<u64, Player>,
    pipeline: Option<wgpu::ComputePipeline>,
    images: HashMap<u64, ImageData>,
    revision: u64,
}

impl Videos {
    pub fn open(
        &mut self,
        id: u64,
        source: VideoSource,
        sink: VideoSink,
    ) -> Result<(), Box<dyn Error>> {
        let (controls, receiver) = mpsc::channel();
        let pending = Arc::new(Mutex::new(None));
        let output = pending.clone();
        let claim = VideoClaim::new(id);
        thread::Builder::new()
            .name(format!("polymer-video-{id}"))
            .spawn(move || {
                let events = sink.events.clone();
                let result = AndroidReader::open(source).and_then(|reader| {
                    if !claim.register(|| VideoImages::resize(id, Some(reader.extent()))) {
                        return Ok(());
                    }
                    let notify = events.clone();
                    let publish = Box::new(move |pixels| {
                        *output.lock().unwrap_or_else(|e| e.into_inner()) = Some(pixels);
                        notify(VideoEvent::Frame);
                        Ok(())
                    });
                    VideoSession::new(reader, sink, publish).run(&receiver)
                });
                claim.register(|| {
                    VideoImages::resize(id, None);
                    if let Err(error) = result {
                        tracing::warn!(%error, "polymer: playing shell video {id} failed");
                        events(VideoEvent::Failed(error.to_string()));
                    }
                });
            })?;
        self.players.insert(
            id,
            Player {
                controls,
                pending,
                texture: None,
                updated: false,
            },
        );
        Ok(())
    }

    pub fn control(&self, id: u64, control: VideoControl) {
        if let Some(player) = self.players.get(&id) {
            let _ = player.controls.send(control);
        }
    }

    pub fn close(&mut self, id: u64) {
        self.players.remove(&id);
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn begin(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut vello::Renderer,
    ) {
        self.images.retain(|_, image| {
            let live = VideoImages::video(image).is_some_and(|id| self.players.contains_key(&id));
            if !live {
                renderer.override_image(image, None);
            }
            live
        });
        for (&id, player) in &mut self.players {
            player.updated = false;
            let Some(pixels) = player
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
            else {
                continue;
            };
            let Some(size) = VideoImages::size(id) else {
                continue;
            };
            let pipeline = self
                .pipeline
                .get_or_insert_with(|| Target::pipeline(device));
            let Ok(pixels) = pixels.bytes() else { continue };
            let bytes = pixels.len() as u64;
            if bytes > u64::from(device.limits().max_storage_buffer_binding_size) {
                tracing::warn!(bytes, "polymer: decoded frame exceeds GPU limits");
                continue;
            }
            if player
                .texture
                .as_ref()
                .is_none_or(|target| target.capacity() < bytes)
            {
                player.texture = Some(Target::new(device, pipeline, size, bytes));
            }
            if let Some(target) = &player.texture {
                target.convert(device, queue, pipeline, pixels);
                player.updated = true;
                self.revision = self.revision.wrapping_add(1);
            }
        }
    }

    pub fn updated(&self, image: &ImageData) -> bool {
        VideoImages::video(image)
            .and_then(|id| self.players.get(&id))
            .is_some_and(|player| player.updated)
    }

    pub fn direct(&self, image: &ImageData) -> Option<wgpu::Texture> {
        let id = VideoImages::video(image)?;
        let target = self.players.get(&id)?.texture.as_ref()?;
        if (target.texture.width(), target.texture.height()) != (image.width, image.height) {
            return None;
        }
        Some(target.texture.clone())
    }

    pub fn texture(&mut self, image: &ImageData) -> Option<wgpu::Texture> {
        let texture = self.direct(image)?;
        self.images
            .entry(image.data.id())
            .or_insert_with(|| image.clone());
        Some(texture)
    }
}
