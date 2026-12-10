use super::{
    BackendProgress, CancelOutcome, RetirementProgress, RetirementWork, SubmissionRef,
    SwapchainBackend,
};
use windows::Win32::{
    Foundation::HANDLE,
    Graphics::{Direct3D11::ID3D11Fence, Direct3D12::ID3D12Fence},
};

/// A native D3D fence observed through its completed value and wake event.
pub trait Win32Fence {
    fn completed_value(&self) -> u64;
    fn arm(&self, value: u64, event: HANDLE) -> windows::core::Result<()>;
}

impl Win32Fence for ID3D11Fence {
    fn completed_value(&self) -> u64 {
        unsafe { self.GetCompletedValue() }
    }
    fn arm(&self, value: u64, event: HANDLE) -> windows::core::Result<()> {
        unsafe { self.SetEventOnCompletion(value, event) }
    }
}

impl Win32Fence for ID3D12Fence {
    fn completed_value(&self) -> u64 {
        unsafe { self.GetCompletedValue() }
    }
    fn arm(&self, value: u64, event: HANDLE) -> windows::core::Result<()> {
        unsafe { self.SetEventOnCompletion(value, event) }
    }
}

/// A queue signal whose completion makes a slot reusable.
pub struct FenceSubmission<F> {
    pub fence: F,
    pub value: u64,
}

impl<F: Win32Fence> FenceSubmission<F> {
    /// A completed value of `u64::MAX` reports device removal.
    pub fn progress(
        released: &impl Win32Fence,
        device_removed: impl FnOnce() -> bool,
        submissions: &[SubmissionRef<'_, Self>],
    ) -> BackendProgress {
        let released = released.completed_value();
        let mut progress = BackendProgress {
            device_lost: released == u64::MAX || device_removed(),
            released,
            ..Default::default()
        };
        for submission in submissions {
            let completed = submission.submission.fence.completed_value();
            if completed == u64::MAX {
                progress.device_lost = true;
            } else if completed >= submission.submission.value {
                progress.completed.push(submission.slot);
            }
        }
        progress
    }

    pub fn arm_progress(
        released: &impl Win32Fence,
        release: Option<u64>,
        submission: Option<&Self>,
        event: HANDLE,
    ) -> windows::core::Result<bool> {
        if let Some(value) = release {
            released.arm(value, event)?;
        }
        if let Some(submission) = submission {
            submission.fence.arm(submission.value, event)?;
        }
        Ok(release.is_some() || submission.is_some())
    }

    pub fn retirement<B: SwapchainBackend<Submission = Self>>(
        backend: &mut B,
        work: &mut RetirementWork<B>,
        released: &impl Win32Fence,
        device_removed: bool,
    ) -> RetirementProgress {
        if device_removed || !work.uncertain.is_empty() || !Self::cancel_acquired(backend, work) {
            return RetirementProgress::Quarantined;
        }
        let release = released.completed_value();
        let mut progress = RetirementProgress::Safe;
        let pending = work
            .submissions
            .iter()
            .map(|(_, submission)| (submission.fence.completed_value(), submission.value))
            .chain(work.publications.iter().map(|&(_, value)| (release, value)))
            .chain(std::iter::once((release, 0)));
        for (completed, needed) in pending {
            if completed == u64::MAX {
                return RetirementProgress::Quarantined;
            }
            if completed < needed {
                progress = RetirementProgress::Pending;
            }
        }
        progress
    }

    fn cancel_acquired<B: SwapchainBackend<Submission = Self>>(
        backend: &mut B,
        work: &mut RetirementWork<B>,
    ) -> bool {
        while let Some((slot, token)) = work.acquired.pop() {
            match backend.cancel_acquire(token) {
                CancelOutcome::Released => {}
                CancelOutcome::Submitted(submission) => work.submissions.push((slot, submission)),
                CancelOutcome::Indeterminate {
                    work: uncertain, ..
                } => {
                    work.uncertain.push(uncertain);
                    return false;
                }
            }
        }
        true
    }
}
