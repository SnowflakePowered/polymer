use dashmap::DashMap;
use gstreamer as gst;
use parking_lot::Mutex;
use polymer_composition::VideoImages;
use std::sync::{Arc, LazyLock};

static FRAMES: LazyLock<DashMap<u64, Arc<VideoFrames>>> = LazyLock::new(DashMap::new);

/// The newest decoded frame of a playing video, waiting for the shell
/// rasterizer to upload it.
pub(crate) struct VideoFrames {
    latest: Mutex<Option<gst::Sample>>,
}

impl VideoFrames {
    pub(super) fn open(id: u64, width: u32, height: u32) -> Arc<Self> {
        let frames = Arc::new(Self {
            latest: Mutex::new(None),
        });
        FRAMES.insert(id, frames.clone());
        VideoImages::resize(id, Some((width, height)));
        frames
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
        *self.latest.lock() = Some(sample);
    }

    /// Takes the newest frame of every open video that drew one since the
    /// last call.
    pub(super) fn take_all() -> Vec<(u64, gst::Sample)> {
        FRAMES
            .iter()
            .filter_map(|entry| Some((*entry.key(), entry.value().latest.lock().take()?)))
            .collect()
    }

    pub(super) fn is_open(id: u64) -> bool {
        FRAMES.contains_key(&id)
    }
}
