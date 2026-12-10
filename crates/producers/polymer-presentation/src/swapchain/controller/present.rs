use super::*;

impl<B: SwapchainBackend> SwapchainController<B> {
    fn take_token(
        &mut self,
        lease: &AppLease,
    ) -> Result<B::AcquireToken, ControllerError<B::Error>> {
        if !Arc::ptr_eq(&lease.identity, &self.identity)
            || lease.generation != self.binding.generation()
        {
            return Err(ControllerError::Contract(
                "stale application lease generation",
            ));
        }
        let state = self
            .slots
            .get_mut(lease.slot.index() as usize)
            .filter(|state| state.serial == lease.serial)
            .ok_or(ControllerError::Contract("stale application lease"))?;
        state.token.take().ok_or(ControllerError::Contract(
            "application lease is no longer owned",
        ))
    }

    pub fn present(
        &mut self,
        lease: AppLease,
        info: B::PresentInfo,
    ) -> Result<PublicationSignal, ControllerError<B::Error>> {
        self.available()?;
        let published = self.publisher.is_some();
        self.submit(lease, info, published)
    }

    /// A replaced WSI generation can finish its outstanding application leases
    /// even after its viewer connection has been superseded.
    pub fn present_retired(
        &mut self,
        lease: AppLease,
        info: B::PresentInfo,
    ) -> Result<PublicationSignal, ControllerError<B::Error>> {
        self.submit(lease, info, false)
    }

    fn submit(
        &mut self,
        lease: AppLease,
        info: B::PresentInfo,
        published: bool,
    ) -> Result<PublicationSignal, ControllerError<B::Error>> {
        // The consumer reads the newest image slot from the ready timeline
        // itself, so every value carries its slot. Values stay below the
        // terminal release value and the native device-removal sentinel.
        let Some(value) = FrameReady::sequence(self.next_value)
            .checked_add(1)
            .map(|sequence| FrameReady::ready_value(sequence, lease.slot.index()))
            .filter(|value| {
                *value < RELEASE_ALL_SYNC_VALUE
                    && FrameReady::sequence(*value) > FrameReady::sequence(self.next_value)
            })
        else {
            self.retiring = Some(RetireReason::CounterExhausted);
            return Err(ControllerError::Retiring(RetireReason::CounterExhausted));
        };
        let token = self.take_token(&lease)?;
        // Reserve before the driver call. Definite failure also consumes the
        // value; partial success can never cause a lower future signal.
        self.next_value = value;
        let signal = PublicationSignal {
            slot: lease.slot,
            generation: lease.generation,
            value,
        };
        match self
            .backend
            .as_mut()
            .unwrap()
            .submit_present(token, info, signal)
        {
            SubmitOutcome::Submitted(submission) => {
                let state = &mut self.slots[signal.slot.index() as usize];
                state.submission = Some(submission);
                state.producer_complete = false;
                if published {
                    state.publication = Some(signal.value);
                    if FrameReady::sequence(signal.value) == 1
                        || FrameReady::sequence(signal.value).is_multiple_of(120)
                    {
                        tracing::debug!(configured_index = self.binding.configured_index(), logical_id = self.binding.logical_id(),
                            generation = signal.generation, slot = signal.slot.index(), ready_value = signal.value,
                            source = ?self.binding.source(), "polymer: virtual frame published");
                    }
                }
                Ok(signal)
            }
            SubmitOutcome::NotSubmitted { token, error } => {
                self.cancel_token(lease.slot, token)?;
                Err(ControllerError::Backend(error))
            }
            SubmitOutcome::Indeterminate { work, error } => {
                self.uncertain.push(work);
                self.retiring = Some(RetireReason::UncertainOperation);
                Err(ControllerError::Backend(error))
            }
        }
    }

    pub fn cancel(&mut self, lease: AppLease) -> Result<(), ControllerError<B::Error>> {
        let token = self.take_token(&lease)?;
        self.cancel_token(lease.slot, token)
    }
    fn cancel_token(
        &mut self,
        slot: ImageSlot,
        token: B::AcquireToken,
    ) -> Result<(), ControllerError<B::Error>> {
        match self.backend.as_mut().unwrap().cancel_acquire(token) {
            CancelOutcome::Released => Ok(()),
            CancelOutcome::Submitted(submission) => {
                let state = &mut self.slots[slot.index() as usize];
                state.submission = Some(submission);
                state.producer_complete = false;
                Ok(())
            }
            CancelOutcome::Indeterminate { work, error } => {
                self.uncertain.push(work);
                self.retiring = Some(RetireReason::UncertainOperation);
                Err(ControllerError::Backend(error))
            }
        }
    }
}
