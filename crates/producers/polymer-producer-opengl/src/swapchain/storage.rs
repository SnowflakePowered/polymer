use super::*;

#[derive(Default)]
pub(super) struct CaptureStore {
    pub(super) entries: dashmap::DashMap<(usize, usize), Mutex<Capture>>,
}
impl CaptureStore {
    pub(super) unsafe fn present_fixed(
        &self,
        hdc: usize,
        context: usize,
        binding: &Arc<FixedSurfaceBinding>,
    ) {
        let stored = self
            .entries
            .entry((hdc, context))
            .or_insert_with(|| Mutex::new(Capture::new(binding.clone())));
        unsafe { stored.lock().present() };
    }
    fn take_context(&self, context: usize) -> Vec<Capture> {
        let keys = self
            .entries
            .iter()
            .filter_map(|entry| (entry.key().1 == context).then_some(*entry.key()))
            .collect::<Vec<_>>();
        keys.into_iter()
            .filter_map(|key| self.entries.remove(&key))
            .map(|(_, capture)| capture.into_inner())
            .collect()
    }
    pub(super) fn context_destroyed(&self, context: usize) {
        for capture in self.take_context(context) {
            capture.context_destroyed();
        }
    }
    pub(super) unsafe fn retire_context(&self, context: usize) {
        for capture in self.take_context(context) {
            unsafe { capture.delete() };
        }
    }
}
