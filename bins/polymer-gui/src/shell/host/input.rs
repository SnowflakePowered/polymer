use super::ShellHost;
use crate::shell::{
    document::{
        DomKeyboardEvent, DomMouseEvent, DomWheelEvent, SharedShellDocument, ShellHitSnapshot,
    },
    protocol::{InputOutcome, PointerKind, PointerSample, ShellInput},
    runtime::CoalescedPointer,
};
use blitz_traits::events::UiEventData;
use std::time::Instant;

impl ShellHost {
    /// Hit tests and dispatches one input against the current document.
    /// `coalesced` holds earlier pointer moves this input replaced.
    pub(super) fn dispatch(
        &mut self,
        window: u8,
        input: ShellInput,
        coalesced: Vec<PointerSample>,
    ) -> InputOutcome {
        let Some(mut document) = self.documents.get(window) else {
            return InputOutcome::default();
        };
        match input {
            ShellInput::Pointer {
                finger,
                kind,
                sample,
                button,
                buttons,
                ctrl_key,
                shift_key,
            } => {
                let Some((hit, x, y)) = Self::hit(&document, sample.x as f32, sample.y as f32)
                else {
                    return InputOutcome::default();
                };
                let samples = Self::coalesced_pointers(&document, coalesced, sample);
                let claimed = document.mouse_event(
                    &mut self.runtime,
                    hit,
                    DomMouseEvent {
                        finger,
                        kind,
                        x,
                        y,
                        button,
                        buttons,
                        ctrl_key,
                        shift_key,
                    },
                    &samples,
                );
                match (kind, button) {
                    (PointerKind::Down, 0) if !matches!(finger, Some((_, false))) => {
                        document.0.borrow().open_native_menu(hit.node_id)
                    }
                    (PointerKind::Down, 2) => {
                        document.0.borrow().open_context_menu(hit.node_id, x, y)
                    }
                    _ => {}
                }
                InputOutcome {
                    claimed,
                    over_tracked_surface: hit.over_tracked_surface,
                }
            }
            ShellInput::Wheel {
                x,
                y,
                horizontal,
                vertical,
                ctrl_key,
                shift_key,
                alt_key,
            } => {
                let Some((hit, x, y)) = Self::hit(&document, x, y) else {
                    return InputOutcome::default();
                };
                let scale_factor = f64::from(document.0.borrow().scale_factor());
                let claimed = document.wheel_event(
                    &mut self.runtime,
                    hit,
                    DomWheelEvent {
                        x,
                        y,
                        horizontal: f64::from(horizontal) / scale_factor,
                        vertical: f64::from(vertical) / scale_factor,
                        ctrl_key,
                        shift_key,
                        alt_key,
                    },
                );
                InputOutcome {
                    claimed,
                    over_tracked_surface: hit.over_tracked_surface,
                }
            }
            ShellInput::Key {
                pressed,
                key,
                code,
                repeat,
                alt_key,
                ctrl_key,
                shift_key,
            } => InputOutcome {
                claimed: document.keyboard_event(
                    &mut self.runtime,
                    DomKeyboardEvent {
                        pressed,
                        key,
                        code,
                        repeat,
                        alt_key,
                        ctrl_key,
                        shift_key,
                    },
                ),
                over_tracked_surface: false,
            },
            ShellInput::Ime(event) => {
                document.ui_event(&mut self.runtime, UiEventData::Ime(event));
                InputOutcome::default()
            }
            ShellInput::Paste(text) => {
                document.ui_event(&mut self.runtime, UiEventData::Paste(text));
                InputOutcome::default()
            }
            ShellInput::PointerLeft => {
                document.0.borrow_mut().clear_pointer_hover();
                InputOutcome::default()
            }
        }
    }

    /// Converts a move and the moves it coalesced into CSS pixels, aged
    /// relative to now.
    fn coalesced_pointers(
        document: &SharedShellDocument,
        coalesced: Vec<PointerSample>,
        sample: PointerSample,
    ) -> Vec<CoalescedPointer> {
        let document = document.0.borrow();
        let now = Instant::now();
        coalesced
            .into_iter()
            .chain(std::iter::once(sample))
            .map(|sample| {
                let (x, y) = document.physical_to_css(sample.x as f32, sample.y as f32);
                CoalescedPointer {
                    x,
                    y,
                    age_ms: now.saturating_duration_since(sample.at).as_secs_f64() * 1000.0,
                }
            })
            .collect()
    }

    /// Hit tests a physical-pixel position, returning the hit and the
    /// position in CSS pixels.
    fn hit(document: &SharedShellDocument, x: f32, y: f32) -> Option<(ShellHitSnapshot, f32, f32)> {
        let document = document.0.borrow();
        let (x, y) = document.physical_to_css(x, y);
        document.hit_test(x, y).map(|hit| (hit, x, y))
    }
}
