mod presentation;

use super::VirtualDxgiDriver;
use polymer_platform_windows::FixedWindowBinding;
use polymer_presentation::swapchain::*;
use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};
use windows::{
    Win32::{Foundation::*, Graphics::Dxgi::*},
    core::{Error, HRESULT, IUnknown, Interface},
};

pub trait DxgiRing:
    SwapchainBackend<
        Error = Error,
        AcquireInfo = (),
        PresentInfo = (),
        ApiAccess: Interface + Send + Sync,
        AcquireToken: Send,
        Submission: Send,
        UncertainWork: Send,
    > + Send
    + 'static
{
    const API: &'static str;
    const ROTATED: bool;
}

struct State<B: DxgiRing> {
    controller: SwapchainController<B>,
    leases: Vec<Option<AppLease>>,
    failed: bool,
}

pub struct DxgiFrontend<B: DxgiRing> {
    state: Option<OwnerCell<State<B>>>,
    buffers: Vec<B::ApiAccess>,
    current: AtomicU32,
    registration: SourceRegistration,
    _fixed_window: FixedWindowBinding,
    pacing: FrameLatency,
}

impl<B: DxgiRing> DxgiFrontend<B> {
    pub fn new(
        mut controller: SwapchainController<B>,
        registration: SourceRegistration,
        fixed_window: FixedWindowBinding,
    ) -> windows::core::Result<Self> {
        let count = controller.profile().image_count;
        let (exposed, leased) = if B::ROTATED { (1, 2) } else { (count, count) };
        let buffers = (0..exposed)
            .map(|index| {
                controller
                    .api_access(ImageSlot::new(index, count).unwrap())
                    .map_err(Self::error)
            })
            .collect::<windows::core::Result<Vec<_>>>()?;
        let mut leases = (0..leased).map(|_| None).collect::<Vec<_>>();
        leases[0] = Some(
            controller
                .acquire(
                    State::<B>::requested(0, leased as usize),
                    AcquireDeadline::after(Duration::from_secs(2)),
                )
                .map_err(Self::error)?,
        );
        Ok(Self {
            state: Some(OwnerCell::new(State {
                controller,
                leases,
                failed: false,
            })),
            buffers,
            current: AtomicU32::new(0),
            registration,
            _fixed_window: fixed_window,
            pacing: FrameLatency::new()?,
        })
    }

    fn error(error: ControllerError<Error>) -> Error {
        match error {
            ControllerError::Backend(error) => error,
            ControllerError::WouldBlock | ControllerError::Timeout => {
                Error::from_hresult(DXGI_ERROR_WAS_STILL_DRAWING)
            }
            error => Error::new(
                DXGI_ERROR_DEVICE_REMOVED,
                format!("virtual {}: {error:?}", B::API),
            ),
        }
    }

    fn enter(&self, deadline: AcquireDeadline) -> windows::core::Result<OwnerCall<'_, State<B>>> {
        self.state
            .as_ref()
            .expect("live frontend")
            .enter_until(deadline)
            .map_err(|error| {
                Error::new(
                    match error {
                        OwnerUnavailable::Busy => DXGI_ERROR_WAS_STILL_DRAWING,
                        OwnerUnavailable::Reentrant => DXGI_ERROR_INVALID_CALL,
                        OwnerUnavailable::Abandoned => DXGI_ERROR_DEVICE_REMOVED,
                    },
                    format!("virtual {} owner unavailable: {error:?}", B::API),
                )
            })
    }

    fn refresh_latency(&self, state: &mut State<B>) {
        state.failed = state.failed || !self.pacing.refresh(&mut state.controller);
        if state.failed {
            self.pacing.signal(true);
        }
    }
}

impl<B: DxgiRing> State<B> {
    fn requested(index: usize, leased: usize) -> Option<ImageSlot> {
        (!B::ROTATED).then(|| ImageSlot::new(index as u32, leased as u32).unwrap())
    }

    fn acquire(
        &mut self,
        index: usize,
        deadline: AcquireDeadline,
        maximum: Option<u32>,
    ) -> windows::core::Result<()> {
        if self.failed {
            return Err(Error::from_hresult(DXGI_ERROR_DEVICE_REMOVED));
        }
        if self.leases[index].is_some()
            && let Some(maximum) = maximum
        {
            self.controller
                .wait_for_pacing(maximum, deadline)
                .map_err(DxgiFrontend::<B>::error)?;
        }
        if self.leases[index].is_none() {
            self.leases[index] = Some(
                self.controller
                    .acquire_paced(Self::requested(index, self.leases.len()), deadline, maximum)
                    .map_err(DxgiFrontend::<B>::error)?,
            );
        }
        Ok(())
    }
}

impl<B: DxgiRing> Drop for DxgiFrontend<B> {
    fn drop(&mut self) {
        let Some(state) = self.state.take().and_then(OwnerCell::into_inner) else {
            return;
        };
        DxgiMaintenance::retire(state.controller.retire(RetireReason::ApplicationDestroyed));
    }
}
