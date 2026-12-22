use dashmap::DashMap;
use parking_lot::Mutex;
use polymer_composition::{VideoClaim, VideoImages};
use polymer_consumer_d3d12::ImportedD3d12Stream;
use polymer_protocol::FrameReady;
use std::sync::{Arc, LazyLock};

static FRAMES: LazyLock<DashMap<u64, Arc<VideoFrames>>> = LazyLock::new(DashMap::new);

/// The frame ring of a playing video, shared with the shell rasterizer that
/// draws its latest frame and releases each slot after reading it.
pub(crate) struct VideoFrames {
    pub device: usize,
    pub stream: ImportedD3d12Stream,
    pub width: u32,
    pub height: u32,
    latest: Mutex<Option<FrameReady>>,
}

impl VideoFrames {
    pub(super) fn open(
        claim: &VideoClaim,
        id: u64,
        device: usize,
        stream: ImportedD3d12Stream,
        width: u32,
        height: u32,
    ) -> Option<Arc<Self>> {
        let frames = Arc::new(Self {
            device,
            stream,
            width,
            height,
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

    pub(super) fn present(&self, ready: FrameReady) {
        *self.latest.lock() = Some(ready);
    }

    pub fn latest(&self) -> Option<FrameReady> {
        *self.latest.lock()
    }
}
