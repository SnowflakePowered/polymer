//! Shared egui input, diagnostics and repaint policy; GPU painting stays in backends.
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
/// A modal question drawn over the whole window, answered once. With choices,
/// confirming replies with the selected index; cancelling always replies `None`.
pub struct OverlayPrompt {
    pub title: String,
    pub message: String,
    pub choices: Vec<PromptChoice>,
    pub selected: usize,
    pub confirm: String,
    pub cancel: String,
    pub reply: Box<dyn FnOnce(Option<usize>) + Send>,
}

pub struct PromptChoice {
    pub label: String,
    pub detail: String,
    pub description: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PromptAction {
    Activate,
    Confirm,
    Cancel,
    Toggle,
    Previous,
    Next,
    Select(usize),
}

pub struct OverlayFrame {
    pub output: egui::FullOutput,
    pub primitives: Vec<egui::ClippedPrimitive>,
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
    loading: Option<String>,
    cleared: bool,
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
        Self::install_prompt_fonts(&context);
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
            loading: None,
            confirm_focused: false,
            cleared: true,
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
        if self.prompts.is_empty() {
            return;
        }
        let choosing = self
            .prompts
            .front()
            .is_some_and(|prompt| !prompt.choices.is_empty());
        match action {
            PromptAction::Activate => self.answer(self.confirm_focused || choosing),
            PromptAction::Confirm => self.answer(true),
            PromptAction::Cancel => self.answer(false),
            PromptAction::Toggle => self.confirm_focused = !self.confirm_focused,
            PromptAction::Previous | PromptAction::Next | PromptAction::Select(_) => {
                self.select(action)
            }
        }
        self.request_immediate_repaint();
    }
    fn select(&mut self, action: PromptAction) {
        let Some(prompt) = self.prompts.front_mut() else {
            return;
        };
        let count = prompt.choices.len();
        if count == 0 {
            return;
        }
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
    fn install_prompt_fonts(context: &egui::Context) {
        let mut fonts = egui::FontDefinitions::default();
        let fallback = fonts.families[&egui::FontFamily::Proportional].clone();
        let directory = std::env::var_os("WINDIR")
            .map(|windows| std::path::PathBuf::from(windows).join("Fonts"));
        for (family, file) in [
            (PROMPT_FONT, "segoeui.ttf"),
            (PROMPT_TITLE_FONT, "seguisb.ttf"),
        ] {
            let mut names = fallback.clone();
            if let Some(bytes) = directory
                .as_ref()
                .and_then(|directory| std::fs::read(directory.join(file)).ok())
            {
                fonts
                    .font_data
                    .insert(family.to_owned(), egui::FontData::from_owned(bytes));
                names.insert(0, family.to_owned());
            }
            fonts
                .families
                .insert(egui::FontFamily::Name(family.into()), names);
        }
        context.set_fonts(fonts);
    }
    fn draw_prompt(
        context: &egui::Context,
        prompt: &OverlayPrompt,
        confirm_focused: bool,
        keys: bool,
    ) -> Option<PromptAction> {
        let screen = context.screen_rect();
        egui::Area::new(egui::Id::new("polymer-prompt-scrim"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(context, |ui| {
                ui.painter().rect_filled(screen, 0.0, SMOKE);
                ui.allocate_rect(screen, egui::Sense::click_and_drag());
            });
        let mut action = context.input(|input| {
            if !keys {
                None
            } else if input.key_pressed(egui::Key::Escape) {
                Some(PromptAction::Cancel)
            } else if input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space) {
                Some(PromptAction::Activate)
            } else if input.key_pressed(egui::Key::ArrowUp) {
                Some(PromptAction::Previous)
            } else if input.key_pressed(egui::Key::ArrowDown) {
                Some(PromptAction::Next)
            } else {
                [egui::Key::ArrowLeft, egui::Key::ArrowRight, egui::Key::Tab]
                    .into_iter()
                    .any(|key| input.key_pressed(key))
                    .then_some(PromptAction::Toggle)
            }
        });
        let width = (screen.width() - 48.0).clamp(280.0, 448.0);
        let inner = width - 2.0 * DIALOG_PADDING;
        egui::Area::new(egui::Id::new("polymer-prompt"))
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(context, |ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                egui::Frame::none()
                    .fill(DIALOG_FILL)
                    .rounding(8.0)
                    .stroke(egui::Stroke::new(1.0_f32, DIALOG_STROKE))
                    .shadow(egui::epaint::Shadow {
                        offset: egui::vec2(0.0, 8.0),
                        blur: 32.0,
                        spread: 0.0,
                        color: egui::Color32::from_black_alpha(140),
                    })
                    .show(ui, |ui| {
                        ui.set_width(width);
                        egui::Frame::none()
                            .inner_margin(egui::Margin::same(DIALOG_PADDING))
                            .show(ui, |ui| {
                                ui.set_width(inner);
                                ui.label(
                                    egui::RichText::new(prompt.title.as_str())
                                        .family(egui::FontFamily::Name(PROMPT_TITLE_FONT.into()))
                                        .size(20.0)
                                        .color(TEXT_PRIMARY),
                                );
                                ui.add_space(12.0);
                                ui.label(
                                    egui::RichText::new(prompt.message.as_str())
                                        .family(egui::FontFamily::Name(PROMPT_FONT.into()))
                                        .size(14.0)
                                        .color(TEXT_SECONDARY),
                                );
                                if let Some(index) = Self::draw_choices(ui, prompt, inner) {
                                    action = Some(PromptAction::Select(index));
                                }
                            });
                        let footer = egui::Frame::none()
                            .fill(FOOTER_FILL)
                            .rounding(egui::Rounding {
                                nw: 0.0,
                                ne: 0.0,
                                sw: 8.0,
                                se: 8.0,
                            })
                            .inner_margin(egui::Margin::same(DIALOG_PADDING))
                            .show(ui, |ui| {
                                ui.set_width(inner);
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let button = (inner - 8.0) / 2.0;
                                ui.horizontal(|ui| {
                                    if Self::fluent_button(
                                        ui,
                                        &prompt.confirm,
                                        button,
                                        true,
                                        confirm_focused || !prompt.choices.is_empty(),
                                    )
                                    .clicked()
                                    {
                                        action = Some(PromptAction::Confirm);
                                    }
                                    if Self::fluent_button(
                                        ui,
                                        &prompt.cancel,
                                        button,
                                        false,
                                        !confirm_focused && prompt.choices.is_empty(),
                                    )
                                    .clicked()
                                    {
                                        action = Some(PromptAction::Cancel);
                                    }
                                });
                            });
                        let top = footer.response.rect;
                        ui.painter().hline(
                            top.x_range(),
                            top.top(),
                            egui::Stroke::new(1.0_f32, DIALOG_STROKE),
                        );
                    });
            });
        action
    }
    fn draw_loading(context: &egui::Context, message: &str) {
        let screen = context.screen_rect();
        egui::Area::new(egui::Id::new("polymer-loading-scrim"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(context, |ui| {
                ui.painter().rect_filled(screen, 0.0, SMOKE);
                ui.allocate_rect(screen, egui::Sense::click_and_drag());
            });
        egui::Area::new(egui::Id::new("polymer-loading"))
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(context, |ui| {
                egui::Frame::none()
                    .fill(DIALOG_FILL)
                    .rounding(8.0)
                    .stroke(egui::Stroke::new(1.0_f32, DIALOG_STROKE))
                    .inner_margin(egui::Margin::same(DIALOG_PADDING))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 16.0;
                            ui.add(egui::Spinner::new().size(24.0).color(ACCENT));
                            ui.label(
                                egui::RichText::new(message)
                                    .family(egui::FontFamily::Name(PROMPT_FONT.into()))
                                    .size(16.0)
                                    .color(TEXT_PRIMARY),
                            );
                        });
                    });
            });
    }
    fn draw_choices(ui: &mut egui::Ui, prompt: &OverlayPrompt, width: f32) -> Option<usize> {
        if prompt.choices.is_empty() {
            return None;
        }
        ui.add_space(16.0);
        let mut clicked = None;
        egui::ScrollArea::vertical()
            .max_height(CHOICE_HEIGHT * 4.0 + 12.0)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for (index, choice) in prompt.choices.iter().enumerate() {
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(width - 8.0, CHOICE_HEIGHT),
                        egui::Sense::click(),
                    );
                    let selected = index == prompt.selected;
                    if selected {
                        response.scroll_to_me(None);
                    }
                    let fill = match (selected, response.hovered()) {
                        (true, _) => egui::Color32::from_white_alpha(21),
                        (false, true) => egui::Color32::from_white_alpha(12),
                        _ => egui::Color32::TRANSPARENT,
                    };
                    let painter = ui.painter();
                    painter.rect_filled(rect, 4.0, fill);
                    if selected {
                        let marker = egui::Rect::from_center_size(
                            egui::pos2(rect.left() + 2.0, rect.center().y),
                            egui::vec2(3.0, 16.0),
                        );
                        painter.rect_filled(marker, 1.5, ACCENT);
                    }
                    let badge = egui::Rect::from_min_size(
                        rect.min + egui::vec2(14.0, (CHOICE_HEIGHT - BADGE_SIZE) / 2.0),
                        egui::Vec2::splat(BADGE_SIZE),
                    );
                    painter.rect_filled(badge, 10.0, ACCENT.gamma_multiply(0.35));
                    painter.text(
                        badge.center(),
                        egui::Align2::CENTER_CENTER,
                        choice.label.chars().next().unwrap_or('?').to_uppercase(),
                        egui::FontId::new(22.0, egui::FontFamily::Name(PROMPT_TITLE_FONT.into())),
                        TEXT_PRIMARY,
                    );
                    let left = badge.right() + 12.0;
                    let lines = [
                        (
                            Some(choice.label.as_str()),
                            15.0,
                            PROMPT_TITLE_FONT,
                            TEXT_PRIMARY,
                        ),
                        (
                            Some(choice.detail.as_str()),
                            12.0,
                            PROMPT_FONT,
                            TEXT_SECONDARY,
                        ),
                        (
                            choice.description.as_deref(),
                            12.0,
                            PROMPT_FONT,
                            TEXT_SECONDARY,
                        ),
                    ];
                    let mut top = rect.top() + 10.0;
                    for (text, size, family, color) in lines {
                        let Some(text) = text else { continue };
                        let mut job = egui::text::LayoutJob::single_section(
                            text.to_owned(),
                            egui::TextFormat::simple(
                                egui::FontId::new(size, egui::FontFamily::Name(family.into())),
                                color,
                            ),
                        );
                        job.wrap =
                            egui::text::TextWrapping::truncate_at_width(rect.right() - left - 12.0);
                        let galley = ui.fonts(|fonts| fonts.layout_job(job));
                        let height = galley.size().y;
                        ui.painter().galley(egui::pos2(left, top), galley, color);
                        top += height + 2.0;
                    }
                    if response.clicked() {
                        clicked = Some(index);
                    }
                }
            });
        clicked
    }
    fn fluent_button(
        ui: &mut egui::Ui,
        text: &str,
        width: f32,
        accent: bool,
        focused: bool,
    ) -> egui::Response {
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, 32.0), egui::Sense::click());
        let pressed = response.is_pointer_button_down_on();
        let hovered = response.hovered();
        let (fill, stroke, text_color) = if accent {
            let fill = match (pressed, hovered) {
                (true, _) => ACCENT.gamma_multiply(0.8),
                (false, true) => ACCENT.gamma_multiply(0.9),
                _ => ACCENT,
            };
            (fill, egui::Stroke::NONE, ACCENT_TEXT)
        } else {
            let fill = match (pressed, hovered) {
                (true, _) => egui::Color32::from_white_alpha(8),
                (false, true) => egui::Color32::from_white_alpha(21),
                _ => egui::Color32::from_white_alpha(15),
            };
            (
                fill,
                egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(24)),
                TEXT_PRIMARY,
            )
        };
        let painter = ui.painter();
        painter.rect(rect, 4.0, fill, stroke);
        if focused {
            painter.rect_stroke(
                rect.expand(3.0),
                7.0,
                egui::Stroke::new(2.0_f32, egui::Color32::WHITE),
            );
        }
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::new(14.0, egui::FontFamily::Name(PROMPT_FONT.into())),
            if pressed {
                text_color.gamma_multiply(0.8)
            } else {
                text_color
            },
        );
        response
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
        let prompt = self.prompts.front();
        let confirm_focused = self.confirm_focused;
        let keys = prompt.is_some() && !std::mem::take(&mut self.fresh_prompt);
        let loading = self.loading.as_deref();
        let mut action = None;
        let mut output = self.context.run(input, |context| {
            if debug {
                draw_debug_overlay(context, diagnostics);
            }
            if let Some(prompt) = prompt {
                action = Self::draw_prompt(context, prompt, confirm_focused, keys);
            } else if let Some(message) = loading {
                Self::draw_loading(context, message);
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
        Some(OverlayFrame { output, primitives })
    }
}
const PROMPT_FONT: &str = "polymer-prompt";
const PROMPT_TITLE_FONT: &str = "polymer-prompt-title";
const DIALOG_PADDING: f32 = 24.0;
const CHOICE_HEIGHT: f32 = 76.0;
const BADGE_SIZE: f32 = 48.0;
const SMOKE: egui::Color32 = egui::Color32::from_black_alpha(102);
const DIALOG_FILL: egui::Color32 = egui::Color32::from_rgb(0x2b, 0x2b, 0x2b);
const FOOTER_FILL: egui::Color32 = egui::Color32::from_rgb(0x20, 0x20, 0x20);
const DIALOG_STROKE: egui::Color32 = egui::Color32::from_rgba_premultiplied(0x0f, 0x0f, 0x0f, 0x0f);
const TEXT_PRIMARY: egui::Color32 = egui::Color32::WHITE;
const TEXT_SECONDARY: egui::Color32 = egui::Color32::from_rgb(0xc5, 0xc5, 0xc5);
const ACCENT: egui::Color32 = egui::Color32::from_rgb(0x60, 0xcd, 0xff);
const ACCENT_TEXT: egui::Color32 = egui::Color32::BLACK;
const EGUI_STATISTICS_REFRESH: Duration = Duration::from_millis(100);
const EGUI_INTERACTION_GRACE: Duration = Duration::from_millis(250);
