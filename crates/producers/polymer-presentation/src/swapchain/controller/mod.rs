mod acquire;
mod present;
mod retire;

use super::*;
use crate::producer::ProducerSession;
use polymer_protocol::{ConsumerApi, FrameReady, RELEASE_ALL_SYNC_VALUE};
use std::{io, sync::Arc};

#[derive(Debug)]
pub enum ControllerError<E> {
    Backend(E),
    Transport(io::Error),
    Contract(&'static str),
    Retiring(RetireReason),
    WouldBlock,
    Timeout,
}

pub struct CreationFailure<B: SwapchainBackend> {
    pub error: ControllerError<B::Error>,
    pub retirement: Option<BackendRetirement<B>>,
}

/// One immutable resource generation and one accepted IPC connection. Call on
/// the backend owner; a hook's owner container must take this value out before
/// calling it, leaving a Busy marker visible to reentrant calls. None of these
/// methods holds a map guard or shared state lock across driver calls or IPC.
pub struct SwapchainController<B: SwapchainBackend> {
    backend: Option<B>,
    permit: Option<super::budget::GenerationPermit>,
    identity: Arc<()>,
    publisher: Option<ProducerSession>,
    binding: Arc<FixedSurfaceBinding>,
    profile: BackendProfile,
    slots: Vec<SlotState<B>>,
    uncertain: Vec<B::UncertainWork>,
    next_value: u64,
    next_lease: u64,
    next_candidate: usize,
    retiring: Option<RetireReason>,
    consumer_release: u64,
    #[cfg(windows)]
    progress: Option<ProgressEvent>,
}

impl<B: SwapchainBackend> SwapchainController<B> {
    pub fn create(
        info: B::CreateInfo,
        binding: Arc<FixedSurfaceBinding>,
        publisher: ProducerSession,
    ) -> Result<Self, CreationFailure<B>> {
        let consumer = publisher.preferred_consumer();
        Self::build(info, binding, consumer, Some(publisher))
    }

    /// A generation with no viewer connection. Presents complete without being published.
    pub fn detached(
        info: B::CreateInfo,
        binding: Arc<FixedSurfaceBinding>,
        consumer: ConsumerApi,
    ) -> Result<Self, CreationFailure<B>> {
        Self::build(info, binding, consumer, None)
    }

    fn build(
        info: B::CreateInfo,
        binding: Arc<FixedSurfaceBinding>,
        consumer: ConsumerApi,
        mut publisher: Option<ProducerSession>,
    ) -> Result<Self, CreationFailure<B>> {
        let permit = super::budget::GenerationPermit::acquire().ok_or(CreationFailure {
            error: ControllerError::Contract(
                "virtual resource generation budget exhausted; retire or recreate the process",
            ),
            retirement: None,
        })?;
        let profile = B::probe(&info, &binding, consumer).map_err(|error| CreationFailure {
            error: ControllerError::Backend(error),
            retirement: None,
        })?;
        profile.validate().map_err(|error| CreationFailure {
            error: ControllerError::Contract(error),
            retirement: None,
        })?;
        let backend = B::create(info, &binding, &profile).map_err(|error| CreationFailure {
            error: ControllerError::Backend(error),
            retirement: None,
        })?;
        if let Some(Err(error)) = publisher
            .as_mut()
            .map(|publisher| publisher.publish(backend.export_descriptor()))
        {
            return Err(CreationFailure {
                error: ControllerError::Transport(error),
                retirement: Some(
                    backend
                        .retire(
                            RetirementWork {
                                submissions: Vec::new(),
                                acquired: Vec::new(),
                                uncertain: Vec::new(),
                                publications: Vec::new(),
                            },
                            RetireReason::ConnectionLost,
                        )
                        .with_permit(permit),
                ),
            });
        }
        let slots = (0..profile.image_count)
            .map(|_| SlotState::default())
            .collect();
        Ok(Self {
            backend: Some(backend),
            permit: Some(permit),
            identity: Arc::new(()),
            publisher,
            binding,
            profile,
            slots,
            uncertain: Vec::new(),
            next_value: 0,
            next_lease: 0,
            next_candidate: 0,
            retiring: None,
            consumer_release: 0,
            #[cfg(windows)]
            progress: ProgressEvent::new().ok(),
        })
    }

    pub fn profile(&self) -> &BackendProfile {
        &self.profile
    }
    pub fn backend(&self) -> &B {
        self.backend.as_ref().expect("live controller")
    }
    /// The oldest publication the consumer has not yet released.
    pub fn pending_release(&self) -> Option<u64> {
        self.slots
            .iter()
            .filter_map(|slot| slot.publication)
            .filter(|&value| value > self.consumer_release)
            .min()
    }
    /// The release value at which `pacing_ready(maximum)` becomes true.
    pub fn pacing_release_target(&self, maximum: u32) -> Option<u64> {
        let mut pending = self
            .slots
            .iter()
            .filter_map(|slot| slot.publication)
            .filter(|&value| value > self.consumer_release)
            .collect::<Vec<_>>();
        let excess = pending.len().checked_sub(maximum as usize)?;
        pending.sort_unstable();
        excess.checked_sub(1).map(|index| pending[index])
    }
    pub fn api_access(&self, slot: ImageSlot) -> Result<B::ApiAccess, ControllerError<B::Error>> {
        if slot.index() >= self.profile.image_count {
            return Err(ControllerError::Contract(
                "image slot belongs to another ring",
            ));
        }
        Ok(self
            .backend
            .as_ref()
            .expect("live controller")
            .api_access(slot))
    }

    fn available(&mut self) -> Result<(), ControllerError<B::Error>> {
        if let Some(reason) = self.retiring {
            return Err(ControllerError::Retiring(reason));
        }
        if self
            .publisher
            .as_ref()
            .is_some_and(|publisher| !publisher.connected())
        {
            self.retiring = Some(RetireReason::ConnectionLost);
            return Err(ControllerError::Retiring(RetireReason::ConnectionLost));
        }
        Ok(())
    }

    pub fn poll(&mut self) -> Result<(), ControllerError<B::Error>> {
        self.available()?;
        let submissions = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(index, state)| {
                state.submission.as_ref().map(|submission| SubmissionRef {
                    slot: ImageSlot::new(index as u32, self.profile.image_count).unwrap(),
                    submission,
                })
            })
            .collect::<Vec<_>>();
        let result = self.backend.as_mut().unwrap().poll_progress(&submissions);
        let progress = match result {
            Ok(progress) => progress,
            Err(error) => {
                self.retiring = Some(RetireReason::UncertainOperation);
                return Err(ControllerError::Backend(error));
            }
        };
        if progress.device_lost {
            self.retiring = Some(RetireReason::DeviceLost);
            return Err(ControllerError::Retiring(RetireReason::DeviceLost));
        }
        self.consumer_release = self.consumer_release.max(progress.released);
        for slot in progress.completed {
            let Some(state) = self.slots.get_mut(slot.index() as usize) else {
                self.retiring = Some(RetireReason::UncertainOperation);
                return Err(ControllerError::Contract(
                    "backend completed a foreign slot",
                ));
            };
            state.producer_complete = true;
        }
        Ok(())
    }
}
