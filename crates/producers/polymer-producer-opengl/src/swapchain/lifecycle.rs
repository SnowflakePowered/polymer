use super::*;
use polymer_presentation::producer::{ConnectionRetry, SessionFailure};

pub(super) struct Capture {
    controller: Option<SwapchainController<ExtCapture>>,
    retired: Vec<BackendRetirement<ExtCapture>>,
    retry: ConnectionRetry,
    binding: Arc<FixedSurfaceBinding>,
}

impl Capture {
    pub(super) fn new(binding: Arc<FixedSurfaceBinding>) -> Self {
        Self {
            controller: None,
            retired: Vec::new(),
            retry: Default::default(),
            binding,
        }
    }

    pub(super) fn context_destroyed(self) {
        if self.controller.is_some() || !self.retired.is_empty() {
            tracing::error!(
                "polymer: retaining OpenGL resources after loss of their cleanup context"
            );
        }
    }

    pub(super) unsafe fn delete(mut self) {
        self.retire(RetireReason::ApplicationDestroyed);
        if !self.retired.is_empty() {
            unsafe { crate::interop::glFinish() };
            self.poll_retired();
        }
        if !self.retired.is_empty() {
            tracing::error!("polymer: retaining OpenGL resources whose GL work did not complete");
        }
    }

    pub(super) unsafe fn present(&mut self) {
        self.poll_retired();
        if self.controller.is_none()
            && self.retry.begin()
            && let Err(error) = unsafe { self.connect() }
        {
            tracing::error!("polymer: OpenGL EXT capture initialization failed: {error}");
        }
        let Some(controller) = self.controller.as_mut() else {
            return;
        };
        match controller
            .acquire(None, AcquireDeadline::Nonblocking)
            .and_then(|lease| controller.present(lease, ()))
        {
            Ok(_) | Err(ControllerError::WouldBlock) => {}
            Err(ControllerError::Retiring(reason)) => self.retire(reason),
            Err(error) => {
                tracing::error!("polymer: OpenGL EXT capture failed: {error:?}");
                self.retire(RetireReason::UncertainOperation);
            }
        }
    }

    fn retire(&mut self, reason: RetireReason) {
        if let Some(controller) = self.controller.take() {
            self.retired.push(controller.retire(reason));
        }
        self.retry = ConnectionRetry::Parked;
        self.poll_retired();
    }

    fn poll_retired(&mut self) {
        self.retired
            .retain_mut(|retirement| retirement.poll() != RetirementProgress::Safe);
    }

    unsafe fn connect(&mut self) -> Result<(), String> {
        let functions = unsafe { GlFunctions::load() }
            .ok_or("GL_EXT_memory_object_win32 and GL_EXT_semaphore_win32 are unavailable")?;
        let name = config::session().map_err(|error| error.to_string())?;
        let Some(session) = ProducerSession::setup_result(ProducerSession::connect(&name))
            .map_err(|error| error.to_string())?
        else {
            self.retry = ConnectionRetry::Parked;
            return Ok(());
        };
        match SwapchainController::create(functions, self.binding.clone(), session) {
            Ok(controller) => {
                let extent = self.binding.extent();
                tracing::debug!(
                    "polymer: attached OpenGL EXT ring {}x{} (surface {:#x}, window {:#x})",
                    extent.width,
                    extent.height,
                    self.binding.logical_id(),
                    self.binding.window().handle
                );
                self.controller = Some(controller);
                Ok(())
            }
            Err(failure) => self.creation_failed(failure),
        }
    }

    fn creation_failed(&mut self, failure: CreationFailure<ExtCapture>) -> Result<(), String> {
        self.retired.extend(failure.retirement);
        self.poll_retired();
        match failure.error {
            ControllerError::Backend(error) => Err(error),
            ControllerError::Transport(error)
                if SessionFailure::classify(&error) == SessionFailure::Connection =>
            {
                Err(error.to_string())
            }
            ControllerError::Transport(error) => {
                tracing::debug!("polymer: capture session parked: {error}");
                self.retry = ConnectionRetry::Parked;
                Ok(())
            }
            error => {
                tracing::error!("polymer: OpenGL EXT capture parked: {error:?}");
                self.retry = ConnectionRetry::Parked;
                Ok(())
            }
        }
    }
}
