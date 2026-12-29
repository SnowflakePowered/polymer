use super::*;

/// A native window script opened with `window.open`, showing the shell
/// document in `slot`.
pub(in crate::app) struct ShellWindow {
    pub(in crate::app) slot: u8,
    pub(in crate::app) window: std::rc::Rc<Window>,
}

impl ShellCoordinator {
    pub(in crate::app) fn request_shell_window(
        &mut self,
        slot: u8,
        title: String,
        width: u32,
        height: u32,
        titlebar: bool,
    ) {
        self.requested_windows.push(slot);
        let _ = self.proxy.send_event(UserEvent::ShellWindowRequested {
            slot,
            title,
            width,
            height,
            titlebar,
            buttons: self.theme.caption_buttons(),
        });
    }

    pub(in crate::app) fn accept_shell_window(&mut self, slot: u8, window: Window) {
        let Some(index) = self
            .requested_windows
            .iter()
            .position(|requested| *requested == slot)
        else {
            return;
        };
        self.requested_windows.remove(index);
        let root = polymer_composition::window_root(slot);
        if let Err(error) = self.compositor.borrow_mut().attach_window(root, &window) {
            tracing::error!("polymer: presenting shell window {slot} failed: {error}");
            self.shell.send(ShellCommand::CloseWindow(slot));
            return;
        }
        window.set_visible(true);
        window.focus_window();
        let size = window.inner_size();
        self.shell.send(ShellCommand::Resize {
            window: slot,
            width: size.width,
            height: size.height,
            scale_factor: window.scale_factor() as f32,
        });
        self.windows.push(ShellWindow {
            slot,
            window: std::rc::Rc::new(window),
        });
        self.compositor.borrow().request_redraw();
    }

    pub(in crate::app) fn shell_window_slot(&self, id: winit::window::WindowId) -> Option<u8> {
        self.windows
            .iter()
            .find(|window| window.window.id() == id)
            .map(|window| window.slot)
    }

    pub(in crate::app) fn close_shell_windows(&mut self) {
        self.requested_windows.clear();
        let slots = self
            .windows
            .iter()
            .map(|window| window.slot)
            .collect::<Vec<_>>();
        for slot in slots {
            self.close_shell_window(slot, false);
        }
    }

    /// Closes the window of `slot`. `user` is true when the user closed it,
    /// which script learns about; script-closed windows are already gone.
    pub(in crate::app) fn close_shell_window(&mut self, slot: u8, user: bool) {
        let Some(index) = self.windows.iter().position(|window| window.slot == slot) else {
            self.requested_windows
                .retain(|requested| *requested != slot);
            return;
        };
        self.compositor
            .borrow_mut()
            .detach_window(polymer_composition::window_root(slot));
        self.windows.remove(index);
        self.settle_prompt();
        if user {
            self.shell.send(ShellCommand::CloseWindow(slot));
        }
        if self.input_window == slot {
            self.input_window = 0;
        }
        if let Err(error) = self.compositor.borrow().commit() {
            tracing::error!("polymer: committing after closing window {slot} failed: {error}");
        }
    }

    pub(in crate::app) fn focus_shell_window(&self, slot: u8) {
        if let Some(window) = self.windows.iter().find(|window| window.slot == slot) {
            window.window.focus_window();
        }
    }

    pub(in crate::app) fn control_shell_window(
        &mut self,
        slot: u8,
        control: polymer_deno::polymer::overlay::WindowControl,
    ) {
        use polymer_deno::polymer::overlay::WindowControl;
        let Some(window) = self.windows.iter().find(|window| window.slot == slot) else {
            return;
        };
        match control {
            WindowControl::Minimize => window.window.set_minimized(true),
            WindowControl::ToggleMaximize => {
                window.window.set_maximized(!window.window.is_maximized())
            }
            WindowControl::Close => self.close_shell_window(slot, true),
            WindowControl::Drag => {
                if let Err(error) = window.window.drag_window() {
                    tracing::warn!(%error, "polymer: could not drag shell window {slot}");
                }
            }
        }
    }

    pub(in crate::app) fn resize_shell_window(&mut self, slot: u8) {
        let Some(window) = self.windows.iter().find(|window| window.slot == slot) else {
            return;
        };
        let size = window.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.shell.send(ShellCommand::Resize {
            window: slot,
            width: size.width,
            height: size.height,
            scale_factor: window.window.scale_factor() as f32,
        });
    }

    /// Focuses the window the game's keyboard input arrives through: the
    /// newest script-opened window, or the main window.
    pub(in crate::app) fn window_size(&self, slot: u8) -> winit::dpi::PhysicalSize<u32> {
        self.windows
            .iter()
            .find(|window| window.slot == slot)
            .map_or_else(
                || self.compositor.borrow_mut().size(),
                |window| window.window.inner_size(),
            )
    }

    pub(in crate::app) fn game_window_slot(&self) -> u8 {
        self.windows.last().map_or(0, |window| window.slot)
    }

    pub(in crate::app) fn focus_game_window(&self) {
        match self.windows.last() {
            Some(window) => window.window.focus_window(),
            None => self.compositor.borrow_mut().focus_host(),
        }
    }

    pub(in crate::app) fn handle_common_window_event(
        &mut self,
        slot: u8,
        event: ShellWindowEvent,
        consumed: bool,
    ) -> Option<ShellWindowEvent> {
        let allow_pointer = !consumed || (slot == 0 && self.input.has_active_pointer_sequence());
        match event {
            ShellWindowEvent::Focused(focused) => {
                if !focused {
                    self.handle_focus_lost();
                }
                self.shell.send(ShellCommand::Focus {
                    window: slot,
                    focused,
                });
            }
            ShellWindowEvent::Modifiers {
                alt,
                shift,
                control,
            } => self.input.set_modifiers(alt, shift, control),
            ShellWindowEvent::CursorLeft => self.shell.input(None, slot, ShellInput::PointerLeft),
            ShellWindowEvent::Keyboard {
                physical_key: Some(code),
                logical_key,
                pressed,
                repeat,
            } if !consumed => {
                self.input_window = slot;
                self.shell_keyboard(pressed, logical_key, code, repeat);
            }
            ShellWindowEvent::CursorMoved { x, y } if allow_pointer => {
                self.input_window = slot;
                self.handle_cursor_moved(x, y, consumed);
            }
            ShellWindowEvent::MouseInput { button, pressed } if allow_pointer => {
                self.input_window = slot;
                self.handle_mouse_button(button, pressed, consumed);
            }
            ShellWindowEvent::Touch { id, x, y, phase }
                if !consumed || self.fingers.contains_key(&(slot, id)) =>
            {
                self.input_window = slot;
                self.handle_finger(id, x, y, phase);
            }
            ShellWindowEvent::MouseWheel {
                horizontal,
                vertical,
            } if !consumed => {
                self.input_window = slot;
                self.handle_mouse_wheel(horizontal, vertical);
            }
            ShellWindowEvent::Ime(event) if !consumed => {
                self.input_window = slot;
                self.handle_ime(event);
            }
            ShellWindowEvent::Keyboard { .. }
            | ShellWindowEvent::CursorMoved { .. }
            | ShellWindowEvent::MouseInput { .. }
            | ShellWindowEvent::Touch { .. }
            | ShellWindowEvent::MouseWheel { .. }
            | ShellWindowEvent::Ime(_) => {}
            other => return Some(other),
        }
        None
    }
}
