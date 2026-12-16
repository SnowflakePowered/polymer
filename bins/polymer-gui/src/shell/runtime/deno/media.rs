use crate::shell::document::{MediaState, ShellDocuments};
use deno_core::{OpState, op2};

#[op2]
#[serde]
pub(super) fn op_media_state(state: &OpState, node: f64) -> Option<MediaState> {
    state
        .borrow::<ShellDocuments>()
        .with_node_mut(node, |shell, node| shell.media().state(node))
        .flatten()
}

shell_ops! {
    fn op_media_load(node: f64) -> bool => |shell, id| shell.load_media(id);
    fn op_media_play(node: f64) => |shell, id| shell.media().play(id);
    fn op_media_pause(node: f64) -> f64 => |shell, id| shell.media().pause(id);
    fn op_media_seek(node: f64, seconds: f64) -> f64 => |shell, id| shell.media().seek(id, seconds);
    fn op_media_configure(node: f64, volume: f32, muted: bool) => |shell, id| {
        shell.configure_media(id, volume, muted);
    };
}
