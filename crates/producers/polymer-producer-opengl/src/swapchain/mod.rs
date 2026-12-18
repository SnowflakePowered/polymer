#[cfg(windows)]
mod context;
#[cfg(windows)]
mod ext;
#[cfg(target_os = "linux")]
pub mod glx;
mod lifecycle;
mod storage;
#[cfg(windows)]
pub mod wgl;
// Per-context capture lifecycle and framebuffer presentation.

#[cfg(windows)]
use ext::ExtCapture as Backend;
#[cfg(target_os = "linux")]
use glx::capture::FdCapture as Backend;
use lifecycle::Capture;
use parking_lot::Mutex;
use polymer_hook::config;
use polymer_presentation::producer::ProducerSession;
use polymer_presentation::swapchain::*;
use std::sync::{Arc, OnceLock};
use storage::CaptureStore;

/// The platform's shared-image backend, as the capture lifecycle drives it.
trait GlBackend: SwapchainBackend<Error = String, AcquireInfo = (), PresentInfo = ()> + Send {
    /// Resolves the interop entry points on the current context.
    unsafe fn load() -> Result<Self::CreateInfo, String>;
    /// Blocks until the current context's GL work completes.
    unsafe fn finish();
}

static CAPTURES: OnceLock<CaptureStore> = OnceLock::new();
static PRESENTATION_LOCK: Mutex<()> = Mutex::new(());

/// # Safety
/// Called on the context-deletion thread before the real WGL call.
#[cfg(windows)]
pub unsafe fn before_delete_context(context: usize) {
    let Some(store) = CAPTURES.get() else {
        return;
    };
    let _presentation = PRESENTATION_LOCK.lock();
    let devices = store
        .entries
        .iter()
        .filter_map(|entry| (entry.key().1 == context).then_some(entry.key().0))
        .collect::<Vec<_>>();
    let Some(_binding) = (unsafe { context::ContextBinding::acquire(context, devices) }) else {
        return;
    };
    unsafe { store.retire_context(context) };
}

/// # Safety
/// The native context must have been successfully deleted.
#[cfg(windows)]
pub unsafe fn after_delete_context(context: usize) {
    let _presentation = PRESENTATION_LOCK.lock();
    if let Some(store) = CAPTURES.get() {
        store.context_destroyed(context);
    }
}
