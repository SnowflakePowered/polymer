use deno_core::{OpState, op2};

use super::{dom::LayoutSnapshot, input::EventResult};

#[derive(Default)]
pub(super) struct BridgeState {
    pub event: EventResult,
    pub layout: std::collections::BTreeMap<u8, LayoutSnapshot>,
    pub reload: bool,
}

#[op2]
pub(super) fn op_post_message(#[serde] _message: serde_json::Value) {}

#[op2(fast)]
pub(super) fn op_shell_reload(state: &mut OpState) {
    state.borrow_mut::<BridgeState>().reload = true;
}
