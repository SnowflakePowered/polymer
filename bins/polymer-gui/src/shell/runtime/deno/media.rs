use crate::shell::document::ShellDocuments;
use deno_core::{OpState, op2};

use crate::shell::document::MediaState;

#[op2]
#[serde]
pub(super) fn op_media_state(state: &OpState, node: f64) -> Option<MediaState> {
    let Some((shared, node)) = state.borrow::<ShellDocuments>().node(node) else {
        return Default::default();
    };
    let mut shell = shared.0.borrow_mut();
    shell.media().state(node)
}

#[op2(fast)]
pub(super) fn op_media_load(state: &OpState, node: f64) -> bool {
    let Some((shared, node)) = state.borrow::<ShellDocuments>().node(node) else {
        return Default::default();
    };
    let mut shell = shared.0.borrow_mut();
    shell.load_media(node)
}

#[op2(fast)]
pub(super) fn op_media_play(state: &OpState, node: f64) {
    let Some((shared, node)) = state.borrow::<ShellDocuments>().node(node) else {
        return Default::default();
    };
    let mut shell = shared.0.borrow_mut();
    shell.media().play(node);
}

#[op2(fast)]
pub(super) fn op_media_pause(state: &OpState, node: f64) -> f64 {
    let Some((shared, node)) = state.borrow::<ShellDocuments>().node(node) else {
        return Default::default();
    };
    let mut shell = shared.0.borrow_mut();
    shell.media().pause(node)
}

#[op2(fast)]
pub(super) fn op_media_seek(state: &OpState, node: f64, seconds: f64) -> f64 {
    let Some((shared, node)) = state.borrow::<ShellDocuments>().node(node) else {
        return Default::default();
    };
    let mut shell = shared.0.borrow_mut();
    shell.media().seek(node, seconds)
}

#[op2(fast)]
pub(super) fn op_media_configure(state: &OpState, node: f64, volume: f32, muted: bool) {
    let Some((shared, node)) = state.borrow::<ShellDocuments>().node(node) else {
        return Default::default();
    };
    let mut shell = shared.0.borrow_mut();
    shell.configure_media(node, volume, muted);
}
