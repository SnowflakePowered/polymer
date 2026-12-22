use dashmap::DashMap;
use gstreamer as gst;
use parking_lot::Mutex;
use polymer_composition::{VideoClaim, VideoImages};
use std::sync::{Arc, LazyLock};

static FRAMES: LazyLock<DashMap<u64, Arc<VideoFrames>>> = LazyLock::new(DashMap::new);

/// The newest decoded frame of a playing video, numbered so each shell
/// placeholder uploads it once.
pub(crate) struct VideoFrames {
    latest: Mutex<Option<(u64, gst::Sample)>>,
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

    pub(super) fn present(&self, sample: gst::Sample) {
        let mut latest = self.latest.lock();
        let number = latest.as_ref().map_or(0, |(number, _)| number + 1);
        *latest = Some((number, sample));
    }

    pub(super) fn get(id: u64) -> Option<Arc<Self>> {
        FRAMES.get(&id).map(|frames| frames.clone())
    }

    pub(super) fn latest(&self) -> Option<(u64, gst::Sample)> {
        self.latest.lock().clone()
    }
}
