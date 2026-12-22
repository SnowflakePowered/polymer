use super::reader::PixelBuffer;
use dashmap::DashMap;
use parking_lot::Mutex;
use polymer_composition::{VideoClaim, VideoImages};
use std::sync::{Arc, LazyLock};

static FRAMES: LazyLock<DashMap<u64, Arc<VideoFrames>>> = LazyLock::new(DashMap::new);

/// The latest decoded frame of a playing video, which the shell rasterizer
/// copies into the texture overriding the video's placeholder.
pub(crate) struct VideoFrames {
    latest: Mutex<Option<(u64, Arc<PixelBuffer>)>>,
}

impl VideoFrames {
    pub(super) fn open(claim: &VideoClaim, id: u64, width: u32, height: u32) -> Option<Arc<Self>> {
        let frames = Arc::new(Self {
            latest: Mutex::new(None),
        });
        claim
            .register(|| {
                FRAMES.insert(id, frames.clone());
                VideoImages::resize(id, Some((width, height)));
            })
            .then_some(frames)
    }

    pub(super) fn close(id: u64, frames: &Arc<Self>) {
        if FRAMES
            .remove_if(&id, |_, open| Arc::ptr_eq(open, frames))
            .is_some()
        {
            VideoImages::resize(id, None);
        }
    }

    pub fn get(id: u64) -> Option<Arc<Self>> {
        FRAMES.get(&id).map(|frames| frames.clone())
    }

    pub(super) fn present(&self, buffer: PixelBuffer) {
        let mut latest = self.latest.lock();
        let number = latest.as_ref().map_or(0, |(number, _)| number + 1);
        *latest = Some((number, Arc::new(buffer)));
    }

    pub fn latest(&self) -> Option<(u64, Arc<PixelBuffer>)> {
        self.latest.lock().clone()
    }
}
