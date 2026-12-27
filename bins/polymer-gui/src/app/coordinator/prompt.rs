use super::*;
use crate::login::GrantRequest;
use eframe::egui::Color32;
use polymer_composition::overlay::{
    OverlayButton, OverlayChoice, OverlayPrompt, OverlayStyle, OverlayText, PromptAction,
};
use polymer_composition::{GlassStyle, NativeGlass};
use polymer_deno::polymer::overlay as request;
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
        } else if pressed & LEFT != 0 {
            PromptAction::Left
        } else if pressed & RIGHT != 0 {
            PromptAction::Right
        } else {
            return;
        };
        let _ = self.proxy.send_event(UserEvent::Prompt(action));
    }
}

impl ShellCoordinator {
    pub(in crate::app) fn confirm_game_close(
        &mut self,
        prepared: bool,
    ) -> tokio::sync::oneshot::Receiver<bool> {
        let (reply, confirmed) = tokio::sync::oneshot::channel();
        let (title, message, confirm, cancel) = if prepared {
            (
                "Cancel the pending launch?",
                "Another game is waiting to start. Cancel that launch and start this game instead?",
                "Cancel launch",
                "Keep launch",
            )
        } else {
            (
                "Force close the current game?",
                "Starting another game will close the current game. Any unsaved progress will be lost.",
                "Force close",
                "Cancel",
            )
        };
        self.show_prompt(
            0,
            OverlayPrompt {
                title: title.into(),
                message: message.into(),
                choices: Vec::new(),
                selected: 0,
                confirm: confirm.into(),
                cancel: cancel.into(),
                panel: None,
                reply: Box::new(move |choice| {
                    let _ = reply.send(choice.is_some());
                }),
            },
        );
        confirmed
    }

    pub(in crate::app) fn show_grant(&mut self, request: GrantRequest) {
        let GrantRequest {
            plugin,
            credential,
            reply,
        } = request;
        self.show_prompt(
            0,
            OverlayPrompt {
                title: "Allow account access?".to_owned(),
                message: format!("{plugin} wants to use your {credential} account."),
                choices: Vec::new(),
                selected: 0,
                confirm: "Allow".to_owned(),
                cancel: "Deny".to_owned(),
                panel: None,
                reply: Box::new(move |allowed| {
                    let _ = reply.send(allowed.is_some());
                }),
            },
        );
    }

    pub(in crate::app) fn set_loading(&mut self, message: Option<String>) -> Result<(), String> {
        self.compositor
            .borrow_mut()
            .set_loading(message)
            .map_err(|error| error.to_string())
    }

    pub(in crate::app) fn set_overlay_style(
        &mut self,
        style: request::OverlayStyle,
    ) -> Result<(), String> {
        let base = OverlayStyle::default();
        let color = |value: Option<String>, fallback: Color32| {
            value.map_or(Ok::<_, String>(fallback), |hex| {
                let [r, g, b, a] = Color32::from_hex(&hex)
                    .map_err(|_| format!("'{hex}' is not a #rrggbb or #rrggbbaa color"))?
                    .to_srgba_unmultiplied();
                let scale = |channel: u8| (u16::from(channel) * u16::from(a) / 255) as u8;
                Ok(Color32::from_rgba_premultiplied(
                    scale(r),
                    scale(g),
                    scale(b),
                    a,
                ))
            })
        };
        let measure = |value: Option<f32>, fallback: f32, least: f32| match value {
            Some(value) if value.is_finite() => Ok(value.max(least)),
            Some(value) => Err(format!("{value} is not a usable overlay size")),
            None => Ok(fallback),
        };
        let text = |request: request::OverlayText, mut text: OverlayText| {
            if !request.font.is_empty() {
                text.set_font(request.font)?;
            }
            text.size = measure(request.size, text.size, 6.0)?.min(160.0);
            text.color = color(request.color, text.color)?;
            text.uppercase = request.uppercase.unwrap_or(text.uppercase);
            Ok::<_, String>(text)
        };
        let glass = |request: Option<request::OverlayGlass>| {
            request
                .map(|glass| {
                    let tint = glass
                        .tint
                        .map(|hex| {
                            Color32::from_hex(&hex)
                                .map(|tint| {
                                    tint.to_srgba_unmultiplied().map(|v| f32::from(v) / 255.)
                                })
                                .map_err(|_| format!("'{hex}' is not a #rrggbb or #rrggbbaa color"))
                        })
                        .transpose()?;
                    let style = match glass.style {
                        Some(request::OverlayGlassStyle::Clear) => GlassStyle::Clear,
                        _ => GlassStyle::Regular,
                    };
                    Ok::<_, String>(NativeGlass { style, tint })
                })
                .transpose()
        };
        let button = |request: request::OverlayButton, button: OverlayButton| {
            let fill = color(request.fill, button.fill)?;
            let text = color(request.text, button.text)?;
            Ok::<_, String>(OverlayButton {
                fill,
                text,
                stroke: color(request.stroke, button.stroke)?,
                focus_fill: color(request.focus_fill, fill)?,
                focus_text: color(request.focus_text, text)?,
                gloss: color(request.gloss, button.gloss)?,
                glow: color(request.glow, button.glow)?,
                strong: request.strong.unwrap_or(button.strong),
                glass: glass(request.glass)?,
            })
        };
        let footer = color(style.footer.or_else(|| style.surface.clone()), base.footer)?;
        let surface = color(style.surface, base.surface)?;
        let border = color(style.border, base.border.color)?;
        let accent = color(style.accent, base.accent)?;
        let selection = color(style.selection, base.selection)?;
        let button_rounding = measure(style.button_rounding, base.button_rounding, 0.0)?;
        let choice = OverlayChoice {
            rounding: measure(style.choice.rounding, button_rounding, 0.0)?,
            marker: style.choice.marker.unwrap_or(base.choice.marker),
            badge: color(style.choice.badge, accent.gamma_multiply(0.35))?,
            hover: color(style.choice.hover, selection.gamma_multiply(0.6))?,
            glow: color(style.choice.glow, base.choice.glow)?,
            lines: measure(style.choice.height, base.choice.lines, 2.0)?.min(12.0),
        };
        let style = OverlayStyle {
            scrim: color(style.scrim, base.scrim)?,
            surface,
            footer,
            border: eframe::egui::Stroke::new(
                measure(style.border_width, base.border.width, 0.0)?,
                border,
            ),
            divider: color(style.divider, border)?,
            shadow: color(style.shadow, base.shadow)?,
            rounding: measure(style.rounding, base.rounding, 0.0)?,
            padding: measure(style.padding, base.padding, 0.0)?,
            width: measure(style.width, base.width, 280.0)?,
            title: text(style.title, base.title)?,
            body: text(style.body, base.body)?,
            centered: matches!(style.align, Some(request::OverlayAlign::Center)),
            title_underline: style.title_underline.unwrap_or(base.title_underline),
            accent,
            selection,
            selection_text: color(style.selection_text, base.selection_text)?,
            button: button(style.button, base.button)?,
            primary: button(style.primary, base.primary)?,
            focus_ring: color(style.focus_ring, base.focus_ring)?,
            button_rounding,
            button_bar: matches!(style.buttons, Some(request::OverlayButtons::Bar)),
            cancel_first: matches!(
                style.button_order,
                Some(request::OverlayButtonOrder::CancelFirst)
            ),
            glass: glass(style.glass)?,
            choice,
        };
        self.compositor.borrow_mut().set_overlay_style(style);
        Ok(())
    }

    /// Shows `prompt` over the shell window of `slot`, or the main window.
    pub(in crate::app) fn show_prompt(&mut self, slot: u8, prompt: OverlayPrompt) {
        let window = self.windows.iter().find(|window| window.slot == slot);
        let shown = match window {
            Some(window) => self.compositor.borrow_mut().show_window_prompt(
                polymer_composition::window_root(slot),
                window.window.clone(),
                prompt,
            ),
            None => self.compositor.borrow_mut().show_prompt(prompt),
        };
        if let Err(error) = shown {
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

    pub(in crate::app) fn prompt_action(&mut self, action: PromptAction) {
        self.compositor.borrow_mut().prompt_action(action);
        self.settle_prompt();
    }

    /// Returns the controllers to the shell and game once every prompt is answered.
    pub(in crate::app) fn settle_prompt(&mut self) {
        if self.prompt_input.is_some() && !self.compositor.borrow().prompt_open() {
            self.input.hub().set_exclusive_listener(None);
            self.prompt_input = None;
        }
    }
}
