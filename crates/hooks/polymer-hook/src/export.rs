//! Lifecycle backend for exported entry points.
use crate::{TerminalCallable, TerminalDetour, TerminalLifecycle};

/// An entry point selected by the guest's dynamic API loader.
/// The export is permanently present; the terminal slot controls dispatch.
pub struct ExportDetour<F>(F);
impl<F: Copy + Send + Sync + 'static> TerminalLifecycle for ExportDetour<F> {
    fn enable(&self) -> Result<(), i32> {
        Ok(())
    }
    fn disable(&self) -> Result<(), i32> {
        Ok(())
    }
}
impl<F: Copy + Send + Sync + 'static> TerminalCallable for ExportDetour<F> {
    type Function = F;
    fn terminal_callable(&self) -> F {
        self.0
    }
}
impl<F: Copy + Send + Sync + 'static> TerminalDetour<F> for ExportDetour<F> {
    fn create(target: F, _detour: F) -> Self {
        Self(target)
    }
}
