use std::{cell::RefCell, rc::Rc};

use deno_core::{OpState, op2};

use super::dom::ScriptNodeId;
use crate::shell::{
    ShellSource,
    document::{SharedShellDocument, ShellDocumentFactory, ShellDocuments, ThemeLocation},
    protocol::{ShellEvent, ShellInbox, ShellOutbox},
};

const BLANK: &str = "<!DOCTYPE html><html><head></head><body></body></html>";

/// Creates the blank documents of windows script opens with `window.open`.
pub(crate) struct WindowOpener {
    pub factory: ShellDocumentFactory,
    pub base_url: String,
    pub theme: ThemeLocation,
    pub inbox: ShellInbox,
    pub outbox: ShellOutbox,
}

/// Opens a window of `width` by `height` CSS pixels, returning its document's
/// script id, or 0 when no window slot is free. Without a `titlebar` the
/// document extends into the title bar.
#[op2(fast)]
pub(super) fn op_window_open(
    state: &OpState,
    #[string] title: &str,
    width: u32,
    height: u32,
    titlebar: bool,
) -> f64 {
    let documents = state.borrow::<ShellDocuments>();
    let opener = state.borrow::<WindowOpener>();
    let Some(slot) = documents.free_slot() else {
        return 0.0;
    };
    let scale_factor = documents.primary().0.borrow().scale_factor();
    let source = ShellSource {
        html: BLANK.into(),
        base_url: opener.base_url.clone(),
        theme: opener.theme.clone(),
        width: (width as f32 * scale_factor) as u32,
        height: (height as f32 * scale_factor) as u32,
        scale_factor,
    };
    let document = SharedShellDocument(Rc::new(RefCell::new(opener.factory.create(
        &source,
        slot,
        opener.inbox.clone(),
        opener.outbox.clone(),
    ))));
    documents.insert(document.clone());
    opener.outbox.send(ShellEvent::OpenWindow {
        window: slot,
        title: title.to_owned(),
        width: source.width,
        height: source.height,
        titlebar,
    });
    let shell = document.0.borrow();
    shell.base().root_node().id.to_script(&shell)
}

#[op2(fast)]
pub(super) fn op_window_close(state: &OpState, slot: u32) {
    let Ok(slot) = u8::try_from(slot) else {
        return;
    };
    if slot != 0 && state.borrow::<ShellDocuments>().remove(slot).is_some() {
        state
            .borrow::<WindowOpener>()
            .outbox
            .send(ShellEvent::CloseWindow(slot));
    }
}

#[op2]
pub(super) fn op_window_command(
    state: &OpState,
    slot: u32,
    #[serde] control: polymer_deno::polymer::overlay::WindowControl,
) {
    if let Ok(slot) = u8::try_from(slot) {
        state
            .borrow::<WindowOpener>()
            .outbox
            .send(ShellEvent::ControlWindow(slot, control));
    }
}

#[op2(fast)]
pub(super) fn op_window_focus(state: &OpState, slot: u32) {
    if let Ok(slot) = u8::try_from(slot) {
        state
            .borrow::<WindowOpener>()
            .outbox
            .send(ShellEvent::FocusWindow(slot));
    }
}
