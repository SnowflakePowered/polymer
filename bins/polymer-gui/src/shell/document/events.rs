use super::{DomTreeExt, SharedShellDocument, ShellDocument, ShellHitSnapshot};
use crate::shell::protocol::PointerKind;
use crate::shell::runtime::{CoalescedPointer, ShellRuntime};
use blitz_dom::{BaseDocument, EventDriver, EventHandler, NodeId, local_name};
use blitz_traits::events::{
    BlitzKeyEvent, BlitzPointerEvent, BlitzPointerId, BlitzWheelDelta, BlitzWheelEvent,
    BlitzWheelPhase, BlitzWheelSource, DomEvent, DomEventData, EventDispatchSource, EventState,
    KeyState, MouseEventButton, MouseEventButtons, Point, PointerCoords, PointerDetails, UiEvent,
    UiEventData,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    str::FromStr,
};
use style_dom::ElementState;

struct DenoEventHandler<'a> {
    runtime: &'a mut ShellRuntime,
    document: Rc<RefCell<ShellDocument>>,
    claimed: Rc<Cell<bool>>,
    ordinary_dom_hit: bool,
    target_override: Option<usize>,
    default_prevented: Option<Rc<Cell<bool>>>,
    samples: &'a [CoalescedPointer],
}

impl EventHandler for DenoEventHandler<'_> {
    fn handle_event(
        &mut self,
        chain: &[NodeId],
        event: &mut DomEvent,
        document: &mut dyn blitz_dom::Document,
        event_state: &mut EventState,
    ) {
        if matches!(
            event.data,
            DomEventData::Focus(_) | DomEventData::FocusIn(_)
        ) && document
            .inner()
            .try_root_element()
            .is_some_and(|root| root.id == event.target)
        {
            return;
        }
        let target = self.target_override.unwrap_or_else(|| {
            let shell = self.document.borrow();
            let node = chain
                .iter()
                .copied()
                .find(|node| shell.is_script_node(*node))
                .unwrap_or(event.target);
            shell.script_id(node) as usize
        });
        let result = self.runtime.dispatch_event(
            event.name(),
            target,
            &event.data,
            event.bubbles,
            event.cancelable,
            self.samples,
        );
        if result.default_prevented {
            if let Some(default_prevented) = &self.default_prevented {
                default_prevented.set(true);
            }
            event_state.prevent_default();
        }
        // Blitz's painter supports hoisted transformed descendants that its
        // hit tester does not yet resolve. If Polymer retargeted this event
        // to the paint-order hit, a native click default against Blitz's
        // different target would be incorrect. Compatibility events and click
        // synthesis still remain owned by EventDriver.
        if self.target_override.is_some() && matches!(event.data, DomEventData::Click(_)) {
            event_state.prevent_default();
        }
        if matches!(event.data, DomEventData::Click(_))
            && Self::keeps_focus(&document.inner(), event.target)
            || matches!(event.data, DomEventData::Wheel(_))
        {
            event_state.prevent_default();
        }
        if result.propagation_stopped {
            event_state.stop_propagation();
        }
        if result.default_prevented || (result.handled && self.ordinary_dom_hit) {
            self.claimed.set(true);
        }
    }
}

impl DenoEventHandler<'_> {
    fn keeps_focus(document: &BaseDocument, target: NodeId) -> bool {
        for node in document.ancestor_nodes(target) {
            if let Some(element) = node.element_data() {
                if element.attr(local_name!("disabled")).is_some() {
                    return false;
                }
                match &*element.name.local {
                    "input" | "select" | "textarea" | "label" | "summary" | "a" => return false,
                    "button" if element.is_submit_button() => return false,
                    _ if node.is_focussable() => return true,
                    _ => {}
                }
            }
        }
        false
    }
}

pub struct DomMouseEvent {
    pub finger: Option<(u64, bool)>,
    pub kind: PointerKind,
    pub x: f32,
    pub y: f32,
    pub button: u8,
    pub buttons: u8,
    pub ctrl_key: bool,
    pub shift_key: bool,
}

pub struct DomKeyboardEvent {
    pub pressed: bool,
    pub key: String,
    pub code: String,
    pub repeat: bool,
    pub alt_key: bool,
    pub ctrl_key: bool,
    pub shift_key: bool,
}

pub struct DomWheelEvent {
    pub x: f32,
    pub y: f32,
    pub horizontal: f64,
    pub vertical: f64,
    pub ctrl_key: bool,
    pub shift_key: bool,
    pub alt_key: bool,
}

impl ShellDocument {
    fn set_pointer_hover(&mut self, target: Option<NodeId>) {
        let next_path = target
            .filter(|target| self.document.as_ref().get_node(*target).is_some())
            .map(|target| self.document.as_ref().node_chain(target))
            .unwrap_or_default();
        // EventDriver may have changed native hover state even when our
        // paint-order target is unchanged. Reconcile the actual node flags.
        let mut changed = false;
        let previous_path = std::mem::take(&mut self.pointer_hover_path);
        for node in previous_path
            .iter()
            .copied()
            .filter(|node| !next_path.contains(node))
        {
            if self.document.as_ref().get_node(node).is_some() {
                self.document
                    .as_mut()
                    .snapshot_node_and(node, ElementState::HOVER, |node| node.unhover());
                changed = true;
            }
        }
        for node in next_path.iter().copied() {
            if self
                .document
                .as_ref()
                .get_node(node)
                .is_some_and(|node| node.is_hovered())
            {
                continue;
            }
            self.document
                .as_mut()
                .snapshot_node_and(node, ElementState::HOVER, |node| node.hover());
            changed = true;
        }
        self.pointer_hover_path = next_path;
        if changed {
            self.dirty = true;
            self.needs_resolve = true;
            self.needs_geometry_sync = true;
        }
    }

    pub fn clear_pointer_hover(&mut self) {
        let native_changed = self.document.as_mut().clear_hover();
        self.set_pointer_hover(None);
        if native_changed {
            self.dirty = true;
            self.needs_resolve = true;
            self.needs_geometry_sync = true;
        }
    }

    fn pointer_target_override(&self, hit: ShellHitSnapshot, x: f32, y: f32) -> Option<usize> {
        let native_script_target = self
            .document
            .as_ref()
            .hit(x, y)
            .and_then(|native| self.script_target(native.node_id));
        (Some(hit.node_id) != native_script_target).then_some(self.script_id(hit.node_id) as usize)
    }

    pub(super) fn mark_changed(&mut self) {
        self.dirty = true;
        self.needs_resolve = true;
        self.needs_geometry_sync = true;
    }

    /// Text editing changes a focused field without a script mutation, so the
    /// field is repainted whenever input may have edited it.
    fn invalidate_text_input(&mut self) {
        let focused = self.document.as_ref().get_focussed_node_id();
        if focused.is_some_and(|node| {
            self.document
                .as_ref()
                .get_node(node)
                .and_then(|node| node.element_data())
                .is_some_and(|element| element.text_input_data().is_some())
        }) {
            self.invalidate();
        }
    }
}

impl SharedShellDocument {
    pub(super) fn flush_events(&self, runtime: &mut ShellRuntime) {
        if self.0.borrow().base().has_pending_events() {
            let handler = self.handler(runtime, Rc::new(Cell::new(false)), false);
            EventDriver::new(&mut self.clone(), handler).flush_pending_events();
        }
    }

    fn handler<'a>(
        &self,
        runtime: &'a mut ShellRuntime,
        claimed: Rc<Cell<bool>>,
        ordinary_dom_hit: bool,
    ) -> DenoEventHandler<'a> {
        DenoEventHandler {
            runtime,
            document: self.0.clone(),
            claimed,
            ordinary_dom_hit,
            target_override: None,
            default_prevented: None,
            samples: &[],
        }
    }

    /// Dispatches a mouse event to a target selected from a shell hit
    /// snapshot. The return value is true when script claims the pointer from
    /// the guest surface below this layer. `samples` are the positions a
    /// pointer move coalesced, ending with its own.
    pub fn mouse_event(
        &mut self,
        runtime: &mut ShellRuntime,
        hit: ShellHitSnapshot,
        event: DomMouseEvent,
        samples: &[CoalescedPointer],
    ) -> bool {
        let DomMouseEvent {
            finger,
            kind,
            x,
            y,
            button,
            buttons,
            ctrl_key,
            shift_key,
        } = event;
        let data = BlitzPointerEvent {
            id: finger.map_or(BlitzPointerId::MOUSE, |(id, _)| BlitzPointerId::finger(id)),
            is_primary: finger.is_none_or(|(_, primary)| primary),
            coords: PointerCoords {
                page_x: x,
                page_y: y,
                screen_x: x,
                screen_y: y,
                client_x: x,
                client_y: y,
            },
            button: match button {
                1 => MouseEventButton::Auxiliary,
                2 => MouseEventButton::Secondary,
                3 => MouseEventButton::Fourth,
                4 => MouseEventButton::Fifth,
                _ => MouseEventButton::Main,
            },
            buttons: MouseEventButtons::from_bits_truncate(buttons),
            mods: {
                let mut modifiers = keyboard_types::Modifiers::empty();
                modifiers.set(keyboard_types::Modifiers::CONTROL, ctrl_key);
                modifiers.set(keyboard_types::Modifiers::SHIFT, shift_key);
                modifiers
            },
            details: PointerDetails::default(),
            element: Point::default(),
            active_pointers: Default::default(),
        };
        let data = match kind {
            PointerKind::Down => UiEventData::PointerDown(data),
            PointerKind::Up => UiEventData::PointerUp(data),
            PointerKind::Cancel => UiEventData::PointerCancel(data),
            PointerKind::Move => UiEventData::PointerMove(data),
        };
        let event = UiEvent::new(data, self.0.borrow().now());
        let claimed = Rc::new(Cell::new(false));
        let target_override = self.0.borrow().pointer_target_override(hit, x, y);
        let handler = DenoEventHandler {
            target_override,
            samples,
            ..self.handler(runtime, claimed.clone(), !hit.over_tracked_surface)
        };
        EventDriver::new(self, handler).handle_ui_event(event);
        let mut shell = self.0.borrow_mut();
        if target_override.is_some() {
            // This clears an incorrect native hit, not a pointer leaving
            // the window. Preserve its cursor (including CSS cursor:none)
            // while replacing the hover ancestry below.
            let cursor = shell.document.as_ref().get_cursor();
            let native_changed = shell.document.as_mut().clear_hover();
            shell.document.as_ref().shell_provider.set_cursor(cursor);
            if native_changed {
                shell.mark_changed();
            }
        }
        shell.set_pointer_hover(Some(hit.node_id));
        if shell.document.as_ref().scrollbar_drag_target().is_some() {
            shell.mark_changed();
        }
        claimed.get()
    }

    pub fn wheel_event(
        &mut self,
        runtime: &mut ShellRuntime,
        hit: ShellHitSnapshot,
        event: DomWheelEvent,
    ) -> bool {
        let mut modifiers = keyboard_types::Modifiers::empty();
        modifiers.set(keyboard_types::Modifiers::ALT, event.alt_key);
        modifiers.set(keyboard_types::Modifiers::CONTROL, event.ctrl_key);
        modifiers.set(keyboard_types::Modifiers::SHIFT, event.shift_key);
        let claimed = Rc::new(Cell::new(false));
        let default_prevented = Rc::new(Cell::new(false));
        let handler = DenoEventHandler {
            default_prevented: Some(default_prevented.clone()),
            ..self.handler(runtime, claimed.clone(), !hit.over_tracked_surface)
        };
        let now = self.0.borrow().now();
        EventDriver::new(self, handler).handle_dom_event(DomEvent::new(
            hit.node_id,
            DomEventData::Wheel(BlitzWheelEvent {
                delta: BlitzWheelDelta::Pixels(-event.horizontal, -event.vertical),
                phase: BlitzWheelPhase::Moved,
                source: BlitzWheelSource::Unknown,
                coords: PointerCoords {
                    page_x: event.x,
                    page_y: event.y,
                    screen_x: event.x,
                    screen_y: event.y,
                    client_x: event.x,
                    client_y: event.y,
                },
                buttons: MouseEventButtons::default(),
                mods: modifiers,
                element: Point::default(),
            }),
            EventDispatchSource::Input,
            now,
        ));
        let mut shell = self.0.borrow_mut();
        if !default_prevented.get() {
            shell.document.as_mut().scroll_node_by_has_changed(
                hit.node_id,
                event.horizontal,
                event.vertical,
            );
        }
        // Native wheel default actions mutate Blitz scroll offsets without a
        // script mutation, so explicitly schedule the resulting repaint.
        shell.mark_changed();
        claimed.get()
    }

    pub fn ui_event(&mut self, runtime: &mut ShellRuntime, data: UiEventData) {
        let handler = self.handler(runtime, Rc::new(Cell::new(false)), false);
        let event = UiEvent::new(data, self.0.borrow().now());
        EventDriver::new(self, handler).handle_ui_event(event);
        self.0.borrow_mut().invalidate_text_input();
    }

    /// Dispatches a regular keyboard event to the shell window.
    pub fn keyboard_event(&mut self, runtime: &mut ShellRuntime, event: DomKeyboardEvent) -> bool {
        let mut modifiers = keyboard_types::Modifiers::empty();
        modifiers.set(keyboard_types::Modifiers::ALT, event.alt_key);
        modifiers.set(keyboard_types::Modifiers::CONTROL, event.ctrl_key);
        modifiers.set(keyboard_types::Modifiers::SHIFT, event.shift_key);
        let key = keyboard_types::Key::from_str(&event.key).unwrap_or(keyboard_types::Key::Named(
            keyboard_types::NamedKey::Unidentified,
        ));
        let text = match &key {
            keyboard_types::Key::Character(text) if event.pressed => Some(text.as_str().into()),
            _ => None,
        };
        let code = keyboard_types::Code::from_str(&event.code)
            .unwrap_or(keyboard_types::Code::Unidentified);
        let data = BlitzKeyEvent {
            key,
            code,
            modifiers,
            location: keyboard_types::Location::Standard,
            is_auto_repeating: event.repeat,
            is_composing: false,
            state: if event.pressed {
                KeyState::Pressed
            } else {
                KeyState::Released
            },
            text,
        };
        let claimed = Rc::new(Cell::new(false));
        let previous_focus = self.0.borrow().document.as_ref().get_focussed_node_id();
        let backspace = cfg!(target_os = "macos")
            && event.pressed
            && data.key == keyboard_types::Key::Named(keyboard_types::NamedKey::Backspace);
        let prevented = Rc::new(Cell::new(false));
        let handler = DenoEventHandler {
            default_prevented: Some(prevented.clone()),
            ..self.handler(runtime, claimed.clone(), false)
        };
        let now = self.0.borrow().now();
        let data = if event.pressed {
            UiEventData::KeyDown(data)
        } else {
            UiEventData::KeyUp(data)
        };
        EventDriver::new(self, handler).handle_ui_event(UiEvent::new(data, now));
        if backspace && !prevented.get() {
            let command = if event.alt_key {
                "deleteWordBackward:"
            } else {
                "deleteBackward:"
            };
            let handler = self.handler(runtime, claimed.clone(), false);
            let binding = UiEventData::AppleStandardKeybinding(command.into());
            EventDriver::new(self, handler).handle_ui_event(UiEvent::new(binding, now));
        }
        let mut shell = self.0.borrow_mut();
        let next_focus = shell.document.as_ref().get_focussed_node_id();
        shell.invalidate_text_input();
        if next_focus != previous_focus {
            if let Some(node) = next_focus {
                use crate::shell::runtime::deno::{ScrollAlignment, ScrollCommand};
                shell.scroll(
                    node,
                    ScrollCommand::IntoView {
                        block: ScrollAlignment::Nearest,
                        inline: ScrollAlignment::Nearest,
                        nearest: false,
                    },
                );
            }
            shell.mark_changed();
        }
        claimed.get()
    }
}
