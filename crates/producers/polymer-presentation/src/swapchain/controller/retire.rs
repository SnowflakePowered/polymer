use super::*;

impl<B: SwapchainBackend> SwapchainController<B> {
    fn retirement_work(&mut self) -> RetirementWork<B> {
        let mut work = RetirementWork {
            submissions: Vec::new(),
            acquired: Vec::new(),
            uncertain: std::mem::take(&mut self.uncertain),
            publications: Vec::new(),
        };
        for (index, state) in self.slots.iter_mut().enumerate() {
            let slot = ImageSlot::new(index as u32, self.profile.image_count).unwrap();
            if let Some(token) = state.token.take() {
                work.acquired.push((slot, token));
            }
            if let Some(submission) = state.submission.take() {
                work.submissions.push((slot, submission));
            }
            if let Some(value) = state.publication {
                work.publications.push((slot, value));
            }
        }
        work
    }
    pub fn retire(mut self, reason: RetireReason) -> BackendRetirement<B> {
        let work = self.retirement_work();
        self.backend
            .take()
            .unwrap()
            .retire(work, self.retiring.unwrap_or(reason))
            .with_permit(self.permit.take().unwrap())
    }
}

impl<B: SwapchainBackend> Drop for SwapchainController<B> {
    fn drop(&mut self) {
        if let Some(backend) = self.backend.take() {
            // Unwinding must never recycle a live API token or submission.
            let work = self.retirement_work();
            std::mem::forget((backend, work, self.permit.take()));
        }
    }
}
