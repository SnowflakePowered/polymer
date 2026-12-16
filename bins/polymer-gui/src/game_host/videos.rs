use super::*;
use crate::shell::protocol::VideoRequest;
use polymer_composition::VideoEvent;

impl GameHost {
    pub fn handle_video(&mut self, id: u64, request: VideoRequest) {
        match request {
            VideoRequest::Open { source, sink } => {
                self.forget_shader_presenter(id);
                let events = sink.events.clone();
                let opened = self.compositor.borrow_mut().open_video(id, source, sink);
                if let Err(error) = opened {
                    events(VideoEvent::Failed(error.to_string()));
                }
            }
            VideoRequest::Control(control) => {
                self.compositor.borrow_mut().control_video(id, control);
                return;
            }
            VideoRequest::Extent { width, height } => {
                self.videos.entry(id).or_default().extent =
                    Extent::new(width.max(1), height.max(1));
            }
            VideoRequest::Close => {
                self.forget_shader_presenter(id);
                self.compositor.borrow_mut().close_video(id);
                self.videos.remove(&id);
            }
        }
        self.sync_surface_shaders();
        self.mark_composition_dirty();
    }
}
