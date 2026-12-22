use dashmap::DashMap;
use std::sync::{
    LazyLock,
    atomic::{AtomicU64, Ordering},
};

static OWNERS: LazyLock<DashMap<u64, u64>> = LazyLock::new(DashMap::new);
static SESSIONS: AtomicU64 = AtomicU64::new(0);

/// One playback session's hold on a video id. Opening the id again hands it to
/// the newer session, so frames a superseded decoder registers late are
/// dropped instead of replacing the newer session's.
pub struct VideoClaim {
    id: u64,
    session: u64,
}

impl VideoClaim {
    pub fn new(id: u64) -> Self {
        let session = SESSIONS.fetch_add(1, Ordering::Relaxed);
        OWNERS.insert(id, session);
        Self { id, session }
    }

    /// Runs `register` if no newer session claimed the id, holding the claim
    /// until it returns.
    pub fn register(&self, register: impl FnOnce()) -> bool {
        OWNERS
            .get(&self.id)
            .filter(|owner| **owner == self.session)
            .map(|_owner| register())
            .is_some()
    }
}

impl Drop for VideoClaim {
    fn drop(&mut self) {
        OWNERS.remove_if(&self.id, |_, owner| *owner == self.session);
    }
}
