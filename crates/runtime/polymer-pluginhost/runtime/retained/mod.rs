mod deadline;
mod event_loop;

use super::InvocationControl;
use actix::{Actor, Context};
pub(crate) use event_loop::{DenoCall, IdleEventLoop};

/// An Actix actor that owns one plugin isolate for longer than a single invocation.
pub(crate) trait RetainedIsolate: Actor<Context = Context<Self>> {
    /// The global extension namespace whose methods `DenoCall::start` invokes.
    const NAMESPACE: &'static str;
    /// The error reported for calls made after the session is cancelled.
    const CLOSED: &'static str;

    fn runtime(&mut self) -> &mut polymer_deno::Runtime;
    fn control(&self) -> &InvocationControl;
    fn plugin_id(&self) -> &str;
}
