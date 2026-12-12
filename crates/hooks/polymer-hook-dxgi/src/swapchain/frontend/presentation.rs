use super::*;

impl<B: DxgiRing> DxgiFrontend<B> {
    fn test(state: &mut State<B>) -> HRESULT {
        if state.failed {
            return DXGI_ERROR_DEVICE_REMOVED;
        }
        state
            .controller
            .poll()
            .map_or_else(|error| Self::error(error).code(), |()| S_OK)
    }

    fn fail(&self, state: &mut State<B>, error: Error) -> HRESULT {
        state.failed = true;
        self.pacing.signal(true);
        if error.code() == DXGI_ERROR_WAS_STILL_DRAWING {
            DXGI_ERROR_DEVICE_REMOVED
        } else {
            error.code()
        }
    }
}

impl<B: DxgiRing> VirtualDxgiDriver for DxgiFrontend<B> {
    fn destroyed(&self) {
        self.registration.release();
    }

    fn buffer(&self, index: u32) -> windows::core::Result<IUnknown> {
        self.buffers
            .get(index as usize)
            .ok_or_else(|| Error::from_hresult(DXGI_ERROR_INVALID_CALL))?
            .cast()
    }
    fn present(&self, _: u32, flags: DXGI_PRESENT) -> HRESULT {
        let no_wait = flags.contains(DXGI_PRESENT_DO_NOT_WAIT);
        let deadline = if no_wait || flags.contains(DXGI_PRESENT_TEST) {
            AcquireDeadline::Nonblocking
        } else {
            AcquireDeadline::after(Duration::from_secs(2))
        };
        let mut state = match self.enter(deadline) {
            Ok(state) => state,
            Err(error) => return error.code(),
        };
        if flags.contains(DXGI_PRESENT_TEST) {
            return Self::test(&mut state);
        }
        let index = self.current.load(Ordering::Acquire) as usize;
        if let Err(error) = state.acquire(index, deadline, None) {
            return error.code();
        }
        let next = (index + 1) % state.leases.len();
        if no_wait && let Err(error) = state.acquire(next, AcquireDeadline::Nonblocking, None) {
            return error.code();
        }
        let lease = state.leases[index].take().unwrap();
        self.pacing.signal(false);
        if let Err(error) = state.controller.present(lease, ()) {
            state.failed = true;
            self.pacing.signal(true);
            return Self::error(error).code();
        }
        let pacing = (!no_wait).then(|| self.pacing.maximum());
        if let Err(error) = state.acquire(next, deadline, pacing) {
            return self.fail(&mut state, error);
        }
        self.current.store(next as u32, Ordering::Release);
        self.refresh_latency(&mut state);
        S_OK
    }
    fn current_index(&self) -> u32 {
        if B::ROTATED {
            0
        } else {
            self.current.load(Ordering::Acquire)
        }
    }
    fn set_maximum_latency(&self, maximum: u32) -> windows::core::Result<()> {
        let mut state = self.enter(AcquireDeadline::after(Duration::from_secs(2)))?;
        self.pacing.set_maximum(maximum);
        self.refresh_latency(&mut state);
        Ok(())
    }
    fn maximum_latency(&self) -> u32 {
        self.pacing.maximum()
    }
    fn latency_handle(&self) -> HANDLE {
        self.pacing.duplicate()
    }
}
