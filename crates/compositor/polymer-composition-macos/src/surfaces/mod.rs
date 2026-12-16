mod presenter;

use crate::video::VideoSurface;

use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_metal::MTLDevice;
use objc2_quartz_core::CALayer;
use polymer_composition::{
    ShaderContent, ShaderControl, SurfaceGroupLayout, VideoControl, VideoSink, VideoSource,
};
use polymer_protocol::FrameReady;
use polymer_renderer::{ReceivedSurface, Renderer};
use polymer_surface::{RgbaScreenshot, SurfaceOffer};
use presenter::Presenter;
use std::{
    collections::HashMap,
    error::Error,
    sync::{Arc, mpsc},
};

pub(crate) struct Surfaces {
    presenters: HashMap<u64, Presenter>,
    videos: HashMap<u64, VideoSurface>,
    owners: HashMap<u64, u64>,
    pub device: Retained<ProtocolObject<dyn MTLDevice>>,
    wake: Arc<dyn Fn() + Send + Sync>,
    contents: (mpsc::Sender<ShaderContent>, mpsc::Receiver<ShaderContent>),
}
impl Surfaces {
    pub fn new(
        device: Retained<ProtocolObject<dyn MTLDevice>>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self {
            device,
            wake,
            presenters: HashMap::new(),
            videos: HashMap::new(),
            owners: HashMap::new(),
            contents: mpsc::channel(),
        }
    }
    /// Imports a stream into its group's presenter, or into one of its own.
    pub fn import(
        &mut self,
        offer: &SurfaceOffer,
        turns: u8,
        group: Option<u64>,
    ) -> Result<Option<u64>, Box<dyn Error>> {
        let connection = offer.connection_id();
        let id = group.unwrap_or(connection);
        self.remove(connection);
        if !self.presenters.contains_key(&id) {
            let presenter = Presenter::new(
                id,
                self.device.clone(),
                self.wake.clone(),
                self.contents.0.clone(),
            )?;
            self.presenters.insert(id, presenter);
        }
        let presenter = self.presenters.get_mut(&id).expect("presenter was created");
        if let Err(error) = presenter.import(offer, turns) {
            if presenter.remove(connection) {
                self.presenters.remove(&id);
            }
            return Err(error);
        }
        self.owners.insert(connection, id);
        Ok(group)
    }
    pub fn clear(&mut self) {
        self.owners.clear();
        self.presenters.clear();
    }
    pub fn layers(&self) -> impl Iterator<Item = (u64, &CALayer)> {
        let presenters = self
            .presenters
            .iter()
            .map(|(&id, presenter)| (id, &**presenter.renderer.layer()));
        let videos = self.videos.iter().map(|(&id, video)| (id, &*video.layer));
        presenters.chain(videos)
    }
    pub fn open_video(
        &mut self,
        id: u64,
        source: VideoSource,
        sink: VideoSink,
    ) -> Result<(), Box<dyn Error>> {
        self.videos.remove(&id);
        let video = VideoSurface::spawn(id, source, sink, self.wake.clone())?;
        self.videos.insert(id, video);
        Ok(())
    }
    pub fn control_video(&self, id: u64, control: VideoControl) {
        if let Some(video) = self.videos.get(&id) {
            video.control(control);
        }
    }
    pub fn close_video(&mut self, id: u64) {
        self.videos.remove(&id);
    }
    pub fn remove(&mut self, connection: u64) {
        let Some(id) = self.owners.remove(&connection) else {
            return;
        };
        if self
            .presenters
            .get_mut(&id)
            .is_some_and(|presenter| presenter.remove(connection))
        {
            self.presenters.remove(&id);
        }
    }
    fn owner(&self, connection: u64) -> Option<&Presenter> {
        self.presenters.get(self.owners.get(&connection)?)
    }
    pub fn set_latest(&mut self, connection: u64, frame: FrameReady) {
        if let Some(presenter) = self
            .owners
            .get(&connection)
            .and_then(|id| self.presenters.get_mut(id))
        {
            presenter.renderer.set_latest(connection, frame);
        }
    }
    pub fn received(&self, connection: u64) -> Vec<ReceivedSurface> {
        self.owner(connection).map_or_else(Vec::new, |presenter| {
            presenter
                .renderer
                .received_surfaces()
                .into_iter()
                .filter(|surface| surface.connection == connection)
                .collect()
        })
    }
    pub fn snapshot(&self, connection: u64) -> Result<Option<RgbaScreenshot>, String> {
        self.owner(connection).map_or(Ok(None), |presenter| {
            presenter
                .renderer
                .snapshot(connection)
                .map_err(|error| error.to_string())
        })
    }
    pub fn pending(&self) -> bool {
        self.presenters.values().any(Presenter::pending)
            || self.videos.values().any(VideoSurface::pending)
    }
    pub fn arrange(&mut self, id: u64, layout: SurfaceGroupLayout) {
        if let Some(presenter) = self.presenters.get_mut(&id) {
            presenter.arrange(layout);
        }
    }
    pub fn control_shader(&mut self, id: u64, control: ShaderControl) -> bool {
        self.presenters
            .get_mut(&id)
            .map(|presenter| presenter.control_shader(control))
            .is_some()
    }
    pub fn try_shader_content(&self) -> Option<ShaderContent> {
        self.contents.1.try_recv().ok()
    }
    pub fn present(&mut self, corners: &[(u64, f32)], scale: f64) -> Result<Option<bool>, String> {
        let mut presented = false;
        for (&id, presenter) in &mut self.presenters {
            let radius = corners
                .iter()
                .find(|(corner, _)| *corner == id)
                .map_or(0., |(_, radius)| *radius);
            presented |= presenter
                .present(radius, scale)
                .map_err(|error| error.to_string())?;
        }
        for video in self.videos.values_mut() {
            presented |= video.present();
        }
        Ok(presented.then_some(true))
    }
}
