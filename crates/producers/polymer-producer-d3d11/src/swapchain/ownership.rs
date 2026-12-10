use super::*;

pub(super) struct ImmediateAccess(ID3D11Multithread);
impl ImmediateAccess {
    pub fn enter(gate: &ID3D11Multithread) -> Self {
        unsafe {
            gate.Enter();
        }
        Self(gate.clone())
    }
}
impl Drop for ImmediateAccess {
    fn drop(&mut self) {
        unsafe {
            self.0.Leave();
        }
    }
}

impl D3d11VirtualBackend {
    pub(super) fn release(
        &self,
        token: WriteToken,
        fence: &ID3D11Fence,
        value: u64,
    ) -> Result<Submission, (WriteToken, Error)> {
        let _access = ImmediateAccess::enter(&self.gate);
        if let Err(error) = unsafe { self.context.Signal(fence, value) } {
            return Err((token, error));
        }
        // A virtual present does not call native DXGI Present, so explicitly
        // submit the D3D11 batch. Signal completion orders all earlier writes.
        unsafe {
            self.context.Flush();
        }
        if let Err(error) = unsafe { self.device.GetDeviceRemovedReason() } {
            return Err((token, error));
        }
        Ok(Submission {
            fence: fence.clone(),
            value,
        })
    }
}
