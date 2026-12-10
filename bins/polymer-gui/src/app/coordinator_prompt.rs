use super::*;
use crate::login::GrantRequest;
use polymer_composition::overlay::{OverlayPrompt, PromptAction};
use polymer_input::{InputEvent, InputListener};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

const ACTIVATE: u32 = 1 << 0;
const BACK: u32 = 1 << 1;
const UP: u32 = 1 << 11;
const DOWN: u32 = 1 << 12;
const LEFT: u32 = 1 << 13;
const RIGHT: u32 = 1 << 14;
const UNSEEN: u32 = u32::MAX;

/// Turns controller presses into prompt actions while a prompt holds the controllers.
struct PromptControllers {
    proxy: EventLoopProxy<UserEvent>,
    buttons: [AtomicU32; 8],
}

impl InputListener for PromptControllers {
    fn on_input(&self, event: InputEvent<'_>) {
        let InputEvent::State { index, state, .. } = event else {
            return;
        };
        let current = state.gamepad.buttons;
        let previous = self.buttons[usize::from(index.get())].swap(current, Ordering::AcqRel);
        if previous == UNSEEN {
            return;
        }
        let pressed = current & !previous;
        let action = if pressed & ACTIVATE != 0 {
            PromptAction::Activate
        } else if pressed & BACK != 0 {
            PromptAction::Cancel
        } else if pressed & UP != 0 {
            PromptAction::Previous
        } else if pressed & DOWN != 0 {
            PromptAction::Next
        } else if pressed & (LEFT | RIGHT) != 0 {
            PromptAction::Toggle
        } else {
            return;
        };
        let _ = self.proxy.send_event(UserEvent::Prompt(action));
    }
}

impl ShellCoordinator {
    pub(super) fn show_grant(&mut self, request: GrantRequest) {
        let GrantRequest {
            plugin,
            credential,
            reply,
        } = request;
        self.show_prompt(OverlayPrompt {
            title: "Allow account access?".to_owned(),
            message: format!("{plugin} wants to use your {credential} account."),
            choices: Vec::new(),
            selected: 0,
            confirm: "Allow".to_owned(),
            cancel: "Deny".to_owned(),
            reply: Box::new(move |allowed| {
                let _ = reply.send(allowed.is_some());
            }),
        });
    }

    pub(super) fn set_loading(&mut self, message: Option<String>) -> Result<(), String> {
        self.compositor
            .borrow_mut()
            .set_loading(message)
            .map_err(|error| error.to_string())
    }

    pub(super) fn show_prompt(&mut self, prompt: OverlayPrompt) {
        if let Err(error) = self.compositor.borrow_mut().show_prompt(prompt) {
            tracing::error!(%error, "polymer: showing a prompt failed");
            return;
        }
        if self.prompt_input.is_none() {
            let listener = PromptControllers {
                proxy: self.proxy.clone(),
                buttons: std::array::from_fn(|_| AtomicU32::new(UNSEEN)),
            };
            let handle = self.input.hub().add_listener(Arc::new(listener));
            self.input.hub().set_exclusive_listener(Some(handle.id()));
            self.prompt_input = Some(handle);
        }
    }

    pub(super) fn prompt_action(&mut self, action: PromptAction) {
        self.compositor.borrow_mut().prompt_action(action);
        self.settle_prompt();
    }

    /// Returns the controllers to the shell and game once every prompt is answered.
    pub(super) fn settle_prompt(&mut self) {
        if self.prompt_input.is_some() && !self.compositor.borrow().prompt_open() {
            self.input.hub().set_exclusive_listener(None);
            self.prompt_input = None;
        }
    }
}
