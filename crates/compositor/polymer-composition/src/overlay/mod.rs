//! Shared egui input, diagnostics and repaint policy; GPU painting stays in backends.
use crate::{ShellImeEvent, ShellWindowEvent};
use polymer_renderer::egui::{
    DebugOverlayModel, InputDiagnostics, RenderTargetExtent, draw_debug_overlay,
};
use polymer_statistics::{FrameMetrics, LiveStatistics, PresentationMetrics, RecorderHandle};
use std::{
    cell::Cell,
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};
use winit::{event::WindowEvent, window::Window};

mod icon;
mod panel;
mod prompt;
mod sheen;
pub use icon::OverlayIcon;
pub use panel::OverlayPanel;
pub use prompt::{
    GlassPane, OverlayBackdrop, OverlayButton, OverlayChoice, OverlayPrompt, OverlayStyle,
    OverlayText, PromptAction, PromptChoice,
};

pub struct OverlayFrame {
    pub output: egui::FullOutput,
    pub primitives: Vec<egui::ClippedPrimitive>,
    /// What the backend draws under this frame, when the style asks for native glass.
    pub backdrop: Option<OverlayBackdrop>,
}
pub struct OverlayState {
    shell_cursor: Cell<egui::CursorIcon>,
    cursor_dirty: Cell<bool>,
    context: egui::Context,
    state: egui_winit::State,
    diagnostics: DebugOverlayModel,
    frames: HashMap<u64, FrameMetrics>,
    statistics: LiveStatistics,
    presentation: PresentationMetrics,
    frequency: f64,
    next_repaint: Instant,
    interactive_until: Option<Instant>,
    counter: fn() -> std::io::Result<u64>,
    debug: bool,
    prompts: VecDeque<OverlayPrompt>,
    confirm_focused: bool,
    fresh_prompt: bool,
    reveal_choice: bool,
    loading: Option<String>,
    cleared: bool,
    style: OverlayStyle,
    native_glass: bool,
}
impl OverlayState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        window: &Window,
        recorder: RecorderHandle,
        consumer: &str,
        backend: &'static str,
        frequency: u64,
        counter: fn() -> std::io::Result<u64>,
        debug: bool,
    ) -> Self {
        let context = egui::Context::default();
        let style = OverlayStyle::default();
        style.install_fonts(&context);
        let state = egui_winit::State::new(
            context.clone(),
            egui::ViewportId::ROOT,
            window,
            Some(window.scale_factor() as f32),
            window.theme(),
            None,
        );
        let diagnostics = DebugOverlayModel {
            backend: "Waiting".to_owned(),
            consumer: consumer.to_owned(),
            ..Default::default()
        };
        Self {
            shell_cursor: Cell::new(egui::CursorIcon::Default),
            cursor_dirty: Cell::new(false),
            context,
            state,
            diagnostics,
            frames: HashMap::new(),
            statistics: LiveStatistics::new(recorder),
            presentation: PresentationMetrics::new(backend),
            frequency: frequency as f64,
            next_repaint: Instant::now(),
            interactive_until: None,
            counter,
            debug,
            prompts: VecDeque::new(),
            fresh_prompt: false,
            reveal_choice: false,
            loading: None,
            confirm_focused: false,
            cleared: true,
            style,
            native_glass: false,
        }
    }

    pub fn set_shell_cursor(&self, window: &Window, icon: Option<cursor_icon::CursorIcon>) {
        let cursor = match icon {
            None => egui::CursorIcon::None,
            Some(cursor_icon::CursorIcon::Alias) => egui::CursorIcon::Alias,
            Some(cursor_icon::CursorIcon::AllScroll) => egui::CursorIcon::AllScroll,
            Some(cursor_icon::CursorIcon::Cell) => egui::CursorIcon::Cell,
            Some(cursor_icon::CursorIcon::ContextMenu) => egui::CursorIcon::ContextMenu,
            Some(cursor_icon::CursorIcon::Copy) => egui::CursorIcon::Copy,
            Some(cursor_icon::CursorIcon::Crosshair) => egui::CursorIcon::Crosshair,
            Some(cursor_icon::CursorIcon::Default) => egui::CursorIcon::Default,
            Some(cursor_icon::CursorIcon::Grab) => egui::CursorIcon::Grab,
            Some(cursor_icon::CursorIcon::Grabbing) => egui::CursorIcon::Grabbing,
            Some(cursor_icon::CursorIcon::Help) => egui::CursorIcon::Help,
            Some(cursor_icon::CursorIcon::Move) => egui::CursorIcon::Move,
            Some(cursor_icon::CursorIcon::NoDrop) => egui::CursorIcon::NoDrop,
            Some(cursor_icon::CursorIcon::NotAllowed) => egui::CursorIcon::NotAllowed,
            Some(cursor_icon::CursorIcon::Pointer) => egui::CursorIcon::PointingHand,
            Some(cursor_icon::CursorIcon::Progress) => egui::CursorIcon::Progress,
            Some(cursor_icon::CursorIcon::EwResize) => egui::CursorIcon::ResizeHorizontal,
            Some(cursor_icon::CursorIcon::NeswResize) => egui::CursorIcon::ResizeNeSw,
            Some(cursor_icon::CursorIcon::NwseResize) => egui::CursorIcon::ResizeNwSe,
            Some(cursor_icon::CursorIcon::NsResize) => egui::CursorIcon::ResizeVertical,
            Some(cursor_icon::CursorIcon::EResize) => egui::CursorIcon::ResizeEast,
            Some(cursor_icon::CursorIcon::SeResize) => egui::CursorIcon::ResizeSouthEast,
            Some(cursor_icon::CursorIcon::SResize) => egui::CursorIcon::ResizeSouth,
            Some(cursor_icon::CursorIcon::SwResize) => egui::CursorIcon::ResizeSouthWest,
            Some(cursor_icon::CursorIcon::WResize) => egui::CursorIcon::ResizeWest,
            Some(cursor_icon::CursorIcon::NwResize) => egui::CursorIcon::ResizeNorthWest,
            Some(cursor_icon::CursorIcon::NResize) => egui::CursorIcon::ResizeNorth,
            Some(cursor_icon::CursorIcon::NeResize) => egui::CursorIcon::ResizeNorthEast,
            Some(cursor_icon::CursorIcon::ColResize) => egui::CursorIcon::ResizeColumn,
            Some(cursor_icon::CursorIcon::RowResize) => egui::CursorIcon::ResizeRow,
            Some(cursor_icon::CursorIcon::Text) => egui::CursorIcon::Text,
            Some(cursor_icon::CursorIcon::VerticalText) => egui::CursorIcon::VerticalText,
            Some(cursor_icon::CursorIcon::Wait) => egui::CursorIcon::Wait,
            Some(cursor_icon::CursorIcon::ZoomIn) => egui::CursorIcon::ZoomIn,
            Some(cursor_icon::CursorIcon::ZoomOut) => egui::CursorIcon::ZoomOut,
            _ => egui::CursorIcon::Default,
        };
        if self.shell_cursor.replace(cursor) != cursor {
            self.cursor_dirty.set(true);
            window.request_redraw();
        }
    }

    pub fn set_backend(&mut self, backend: String) {
        self.diagnostics.backend = backend;
    }
    pub fn set_input_diagnostics(&mut self, diagnostics: InputDiagnostics) {
        if self.diagnostics.input != diagnostics {
            self.diagnostics.input = diagnostics;
            self.request_immediate_repaint();
        }
    }
    pub fn add_surface(
        &mut self,
        connection: u64,
        surface: u64,
        target: u32,
        extent: polymer_renderer::Extent,
    ) {
        self.frames
            .insert(connection, FrameMetrics::new(connection, surface, target));
        let render_targets = &mut self.diagnostics.render_targets;
        render_targets.retain(|render_target| render_target.connection != connection);
        render_targets.push(RenderTargetExtent {
            connection,
            target,
            extent,
        });
        render_targets.sort_by_key(|render_target| render_target.target);
    }
    pub fn observe_frame_at(
        &mut self,
        connection: u64,
        frame: polymer_protocol::FrameReady,
        observed_qpc: Option<u64>,
    ) {
        let observed_qpc = observed_qpc.or_else(|| (self.counter)().ok()).unwrap_or(0);
        if let Some(metrics) = self.frames.get_mut(&connection) {
            metrics.observe(frame.frame_number, observed_qpc, self.frequency);
        }
        self.diagnostics.frame_number = frame.frame_number;
        self.diagnostics.slot = frame.slot;
    }
    pub fn record_present(&mut self, carried_new_frame: bool) {
        self.presentation.record_present(carried_new_frame);
    }
    pub fn record_clock(&mut self) {
        self.presentation.record_clock();
    }
    pub fn set_debug_bar_bottom(&mut self, bottom: bool) {
        self.diagnostics.bottom = bottom;
        self.request_immediate_repaint();
    }

    pub fn set_note(&mut self, note: &str) {
        let notes = &mut self.diagnostics.notes;
        if note.is_empty() {
            notes.clear();
        } else if notes.first().is_none_or(|first| first != note) {
            notes.clear();
            notes.push(note.to_owned());
        }
    }
    pub fn remove_target(&mut self, connection: u64) {
        self.frames.remove(&connection);
        self.diagnostics
            .render_targets
            .retain(|render_target| render_target.connection != connection);
        self.statistics.remove_connection(connection);
        self.diagnostics.statistics = self.statistics.snapshot().clone();
    }
    pub fn on_window_event(
        &mut self,
        window: &Window,
        event: &WindowEvent,
    ) -> egui_winit::EventResponse {
        self.state.on_window_event(window, event)
    }
    /// Types what a system keyboard outside of winit reports into the open
    /// prompt, and returns whether one took it. egui drops a commit that
    /// follows a cleared preedit, so committed text arrives as plain text.
    pub fn on_system_keyboard(&mut self, event: &ShellWindowEvent) -> bool {
        if !self.prompt_open() {
            return false;
        }
        let event = match event {
            ShellWindowEvent::Ime(ShellImeEvent::Preedit(text, _)) => {
                egui::Event::Ime(egui::ImeEvent::Preedit(text.clone()))
            }
            ShellWindowEvent::Ime(ShellImeEvent::Commit(text)) => egui::Event::Text(text.clone()),
            ShellWindowEvent::Keyboard {
                logical_key,
                pressed,
                repeat,
                ..
            } => {
                let Some(key) = egui::Key::from_name(logical_key) else {
                    return true;
                };
                egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: *pressed,
                    repeat: *repeat,
                    modifiers: egui::Modifiers::NONE,
                }
            }
            _ => return true,
        };
        self.state.egui_input_mut().events.push(event);
        true
    }
    pub fn note_interaction(&mut self, now: Instant) {
        self.interactive_until = Some(now + EGUI_INTERACTION_GRACE);
        self.next_repaint = self.next_repaint.min(now);
    }
    fn interactive(&self, now: Instant) -> bool {
        self.interactive_until.is_some_and(|until| now < until)
    }
    pub fn repaint_due(&self, now: Instant) -> bool {
        !self.idle() && (self.cursor_dirty.get() || self.next_repaint <= now)
    }
    pub fn next_repaint(&self) -> Option<Instant> {
        (!self.idle()).then_some(self.next_repaint)
    }
    /// Whether a window without the debug overlay has nothing left to draw.
    pub fn idle(&self) -> bool {
        !self.debug && self.prompts.is_empty() && self.loading.is_none() && self.cleared
    }
    /// Covers the window with a progress card until cleared with `None`.
    pub fn set_loading(&mut self, message: Option<String>) {
        self.loading = message;
        self.cleared = false;
        self.request_immediate_repaint();
    }
    /// Lets prompts ask for native glass, which the backend draws from each
    /// frame's [`OverlayBackdrop`].
    pub fn enable_native_glass(&mut self) {
        self.native_glass = true;
    }
    pub fn set_style(&mut self, style: OverlayStyle) {
        style.install_fonts(&self.context);
        self.style = style;
        self.request_immediate_repaint();
    }
    pub fn prompt_open(&self) -> bool {
        !self.prompts.is_empty()
    }
    pub fn push_prompt(&mut self, prompt: OverlayPrompt) {
        self.fresh_prompt |= self.prompts.is_empty();
        self.prompts.push_back(prompt);
        self.cleared = false;
        self.request_immediate_repaint();
    }
    pub fn prompt_action(&mut self, action: PromptAction) {
        let Some(prompt) = self.prompts.front_mut() else {
            return;
        };
        self.next_repaint = Instant::now();
        if let Some(panel) = &mut prompt.panel {
            if action == PromptAction::Confirm || panel.act(&self.context, action) {
                self.answer(false);
            }
            return;
        }
        let choosing = !prompt.choices.is_empty();
        match action {
            PromptAction::Activate => self.answer(self.confirm_focused || choosing),
            PromptAction::Confirm => self.answer(true),
            PromptAction::Cancel => self.answer(false),
            PromptAction::Toggle | PromptAction::Left | PromptAction::Right => {
                self.confirm_focused = !self.confirm_focused;
            }
            PromptAction::Previous | PromptAction::Next | PromptAction::Select(_) => {
                self.select(action)
            }
        }
    }
    fn select(&mut self, action: PromptAction) {
        let Some(prompt) = self.prompts.front_mut() else {
            return;
        };
        let count = prompt.choices.len();
        if count == 0 {
            return;
        }
        self.reveal_choice = matches!(action, PromptAction::Previous | PromptAction::Next);
        prompt.selected = match action {
            PromptAction::Previous => (prompt.selected + count - 1) % count,
            PromptAction::Next => (prompt.selected + 1) % count,
            PromptAction::Select(index) => index.min(count - 1),
            _ => prompt.selected,
        };
    }
    fn answer(&mut self, confirmed: bool) {
        if let Some(prompt) = self.prompts.pop_front() {
            (prompt.reply)(confirmed.then_some(prompt.selected));
        }
        self.confirm_focused = false;
        self.fresh_prompt = true;
    }
    pub fn request_immediate_repaint(&mut self) {
        self.next_repaint = Instant::now();
    }
    pub fn prepare(&mut self, window: &Window) -> Option<OverlayFrame> {
        let now = Instant::now();
        let interactive = self.interactive(now);
        if !interactive && !self.repaint_due(now) {
            return None;
        }
        if self.idle() {
            return None;
        }
        self.next_repaint = now + EGUI_STATISTICS_REFRESH;
        if self.debug {
            self.diagnostics.statistics = self.statistics.sample().clone();
        }
        let input = self.state.take_egui_input(window);
        let diagnostics = &self.diagnostics;
        let debug = self.debug;
        let mut prompt = self.prompts.front_mut();
        let confirm_focused = self.confirm_focused;
        let keys = prompt.is_some() && !std::mem::take(&mut self.fresh_prompt);
        let reveal_choice = std::mem::take(&mut self.reveal_choice) || !keys;
        let loading = self.loading.as_deref();
        let style = &self.style;
        let mut action = None;
        let mut backdrop = None;
        let native_glass = self.native_glass;
        let mut output = self.context.run(input, |context| {
            backdrop = (native_glass && style.uses_glass()).then(OverlayBackdrop::default);
            if debug {
                draw_debug_overlay(context, diagnostics);
            }
            if let Some(prompt) = prompt.as_deref_mut() {
                action = style.draw_prompt(
                    context,
                    prompt,
                    confirm_focused,
                    keys,
                    reveal_choice,
                    &mut backdrop,
                );
            } else if let Some(message) = loading {
                style.draw_loading(context, message, &mut backdrop);
            }
        });
        if let Some(action) = action {
            self.prompt_action(action);
        }
        if self.prompts.is_empty() && self.loading.is_none() && action.is_none() {
            self.cleared = true;
        }
        // Egui owns the cursor only over its UI (or during a drag). Feed the
        // shell cursor through the same writer/cache when returning to the DOM.
        if !self.context.wants_pointer_input() && !self.context.is_using_pointer() {
            output.platform_output.cursor_icon = self.shell_cursor.get();
        }
        self.cursor_dirty.set(false);
        self.state
            .handle_platform_output(window, std::mem::take(&mut output.platform_output));
        let primitives = self
            .context
            .tessellate(std::mem::take(&mut output.shapes), output.pixels_per_point);
        if interactive {
            let requested = output
                .viewport_output
                .get(&egui::ViewportId::ROOT)
                .map_or(Duration::ZERO, |viewport| viewport.repaint_delay);
            self.next_repaint = now + requested.min(EGUI_STATISTICS_REFRESH);
        }
        if self.context.is_using_pointer() || self.context.wants_pointer_input() {
            self.note_interaction(now);
        }
        Some(OverlayFrame {
            output,
            primitives,
            backdrop,
        })
    }
}
const EGUI_STATISTICS_REFRESH: Duration = Duration::from_millis(100);
const EGUI_INTERACTION_GRACE: Duration = Duration::from_millis(250);
