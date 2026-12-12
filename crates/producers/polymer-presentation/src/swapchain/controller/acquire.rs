use super::*;

impl<B: SwapchainBackend> SwapchainController<B> {
    /// DXGI can request a specific logical image, Vulkan can acquire any free
    /// image. A retained displayed image does not block other ring candidates.
    pub fn acquire(
        &mut self,
        requested: Option<ImageSlot>,
        deadline: AcquireDeadline,
    ) -> Result<AppLease, ControllerError<B::Error>>
    where
        B::AcquireInfo: Default,
    {
        self.acquire_paced(requested, deadline, None)
    }

    /// The transport retains the latest displayed publication. The latency
    /// allowance limits additional queued frames without requiring that last
    /// displayed image to be released before its replacement can be produced.
    pub fn acquire_paced(
        &mut self,
        requested: Option<ImageSlot>,
        deadline: AcquireDeadline,
        maximum_latency: Option<u32>,
    ) -> Result<AppLease, ControllerError<B::Error>>
    where
        B::AcquireInfo: Default,
    {
        self.acquire_with_info(
            requested,
            deadline,
            maximum_latency,
            &B::AcquireInfo::default(),
        )
    }

    pub fn acquire_with_info(
        &mut self,
        requested: Option<ImageSlot>,
        deadline: AcquireDeadline,
        maximum_latency: Option<u32>,
        info: &B::AcquireInfo,
    ) -> Result<AppLease, ControllerError<B::Error>> {
        if maximum_latency == Some(0) {
            return Err(ControllerError::Contract("frame latency must be nonzero"));
        }
        loop {
            self.poll()?;
            let paced = maximum_latency.is_none_or(|maximum| self.pacing_ready(maximum));
            if paced && let Some(lease) = self.try_acquire(requested, info)? {
                return Ok(lease);
            }
            let release = match maximum_latency {
                Some(maximum) if !paced => self.pacing_release_target(maximum),
                _ => self.pending_release(),
            };
            self.wait_for_progress(deadline, release)?;
        }
    }
    /// Blocks until `release` is released or the oldest handoff completes.
    /// Backends without native events fall back to pausing.
    fn wait_for_progress(
        &self,
        deadline: AcquireDeadline,
        release: Option<u64>,
    ) -> Result<(), ControllerError<B::Error>> {
        let AcquireDeadline::Until(until) = deadline else {
            return Err(ControllerError::WouldBlock);
        };
        if deadline.expired() {
            return Err(ControllerError::Timeout);
        }
        #[cfg(windows)]
        if let Some(event) = &self.progress
            && self
                .backend()
                .arm_progress(release, self.oldest_in_flight(), event.handle())
                .map_err(ControllerError::Backend)?
        {
            event.wait(until.saturating_duration_since(std::time::Instant::now()));
            return Ok(());
        }
        #[cfg(not(windows))]
        let _ = (release, until);
        deadline.pause();
        Ok(())
    }
    pub fn pacing_ready(&self, maximum: u32) -> bool {
        maximum != 0
            && self
                .slots
                .iter()
                .filter(|slot| {
                    slot.publication
                        .is_some_and(|value| value > self.consumer_release)
                })
                .count()
                <= maximum as usize
    }
    pub fn oldest_in_flight(&self) -> Option<&B::Submission> {
        self.slots
            .iter()
            .filter(|slot| slot.token.is_none() && !slot.producer_complete)
            .filter(|slot| slot.submission.is_some())
            .min_by_key(|slot| slot.serial)
            .and_then(|slot| slot.submission.as_ref())
    }
    pub fn wait_for_pacing(
        &mut self,
        maximum: u32,
        deadline: AcquireDeadline,
    ) -> Result<(), ControllerError<B::Error>> {
        if maximum == 0 {
            return Err(ControllerError::Contract("frame latency must be nonzero"));
        }
        loop {
            self.poll()?;
            if self.pacing_ready(maximum) {
                return Ok(());
            }
            self.wait_for_progress(deadline, self.pacing_release_target(maximum))?;
        }
    }

    fn try_acquire(
        &mut self,
        requested: Option<ImageSlot>,
        info: &B::AcquireInfo,
    ) -> Result<Option<AppLease>, ControllerError<B::Error>> {
        if requested.is_some_and(|slot| slot.index() >= self.profile.image_count) {
            return Err(ControllerError::Contract(
                "requested slot outside this ring",
            ));
        }
        let count = requested.map_or(self.slots.len(), |_| 1);
        for offset in 0..count {
            let index = requested
                .map_or((self.next_candidate + offset) % self.slots.len(), |slot| {
                    slot.index() as usize
                });
            if let Some(lease) = self.acquire_slot(index, info)? {
                self.next_candidate = (index + 1) % self.slots.len();
                return Ok(Some(lease));
            }
        }
        Ok(None)
    }

    fn acquire_slot(
        &mut self,
        index: usize,
        info: &B::AcquireInfo,
    ) -> Result<Option<AppLease>, ControllerError<B::Error>> {
        let state = &mut self.slots[index];
        if state.token.is_some() || !state.producer_complete {
            return Ok(None);
        }
        if state
            .publication
            .is_some_and(|value| value > self.consumer_release)
        {
            return Ok(None);
        }
        let Some(serial) = self.next_lease.checked_add(1) else {
            self.retiring = Some(RetireReason::CounterExhausted);
            return Err(ControllerError::Retiring(RetireReason::CounterExhausted));
        };
        let slot = ImageSlot::new(index as u32, self.profile.image_count).unwrap();
        let prerequisite = ReusePrerequisite {
            generation: self.binding.generation(),
        };
        match self
            .backend
            .as_mut()
            .unwrap()
            .poll_acquire(slot, &prerequisite, info)
        {
            AcquirePoll::Pending => Ok(None),
            AcquirePoll::Acquired(token) => {
                state.token = Some(token);
                state.serial = serial;
                state.submission = None;
                state.publication = None;
                self.next_lease = serial;
                Ok(Some(AppLease {
                    identity: self.identity.clone(),
                    slot,
                    generation: self.binding.generation(),
                    serial,
                }))
            }
            AcquirePoll::Failed(error) => Err(ControllerError::Backend(error)),
            AcquirePoll::Indeterminate { work, error } => {
                self.uncertain.push(work);
                self.retiring = Some(RetireReason::UncertainOperation);
                Err(ControllerError::Backend(error))
            }
        }
    }
}
