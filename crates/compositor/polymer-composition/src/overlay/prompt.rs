use super::{OverlayIcon, OverlayPanel, sheen::Sheen};
use crate::NativeGlass;
use egui::{Color32, FontFamily, FontId, Stroke};

pub(super) const PROMPT_FONT: &str = "polymer-prompt";
pub(super) const PROMPT_TITLE_FONT: &str = "polymer-prompt-title";

/// A modal question drawn over the whole window, answered once. With choices,
/// confirming replies with the selected index; cancelling always replies `None`.
pub struct OverlayPrompt {
    pub title: String,
    pub message: String,
    pub choices: Vec<PromptChoice>,
    pub selected: usize,
    pub confirm: String,
    pub cancel: String,
    /// Drawn in place of the message, choices and confirm button.
    pub panel: Option<Box<dyn OverlayPanel>>,
    pub reply: Box<dyn FnOnce(Option<usize>) + Send>,
}

pub struct PromptChoice {
    pub label: String,
    pub detail: String,
    pub description: Option<String>,
    pub icon: Option<OverlayIcon>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PromptAction {
    Activate,
    Confirm,
    Cancel,
    Toggle,
    Previous,
    Next,
    Left,
    Right,
    Select(usize),
}

impl PromptAction {
    /// The action of the key pressed this frame, leaving Space alone while `typing`.
    pub(super) fn from_keys(input: &egui::InputState, typing: bool) -> Option<Self> {
        [
            (egui::Key::Escape, Self::Cancel),
            (egui::Key::Enter, Self::Activate),
            (egui::Key::Space, Self::Activate),
            (egui::Key::ArrowUp, Self::Previous),
            (egui::Key::ArrowDown, Self::Next),
            (egui::Key::ArrowLeft, Self::Left),
            (egui::Key::ArrowRight, Self::Right),
            (egui::Key::Tab, Self::Toggle),
        ]
        .into_iter()
        .find(|(key, _)| input.key_pressed(*key) && !(typing && *key == egui::Key::Space))
        .map(|(_, action)| action)
    }
}

#[derive(Clone)]
pub struct OverlayText {
    pub font: Option<Vec<u8>>,
    pub size: f32,
    pub color: Color32,
    pub uppercase: bool,
}

impl OverlayText {
    /// Replaces the font once it parses, since egui panics on a font it cannot read.
    pub fn set_font(&mut self, bytes: Vec<u8>) -> Result<(), String> {
        ab_glyph::FontRef::try_from_slice(&bytes)
            .map_err(|error| format!("the overlay font could not be read: {error}"))?;
        self.font = Some(bytes);
        Ok(())
    }

    pub(super) fn text(&self, text: &str) -> String {
        if self.uppercase {
            text.to_uppercase()
        } else {
            text.to_owned()
        }
    }

    pub(super) fn rich(&self, text: &str, family: &str) -> egui::RichText {
        egui::RichText::new(self.text(text))
            .family(FontFamily::Name(family.into()))
            .size(self.size)
            .color(self.color)
    }
}

#[derive(Clone, Copy)]
pub struct OverlayButton {
    pub fill: Color32,
    pub text: Color32,
    pub stroke: Color32,
    pub focus_fill: Color32,
    pub focus_text: Color32,
    /// A glossy highlight over the fill.
    pub gloss: Color32,
    /// Light around the edge of the focused button.
    pub glow: Color32,
    /// Sets the label in the title font.
    pub strong: bool,
    /// Native glass under the button, replacing `fill` where the backend draws it.
    pub glass: Option<NativeGlass>,
}

/// The rows of a prompt that offers choices.
#[derive(Clone, Copy)]
pub struct OverlayChoice {
    pub rounding: f32,
    /// Draws an accent bar beside the selected row.
    pub marker: bool,
    pub badge: Color32,
    pub hover: Color32,
    /// Light along the top and bottom of the selected row.
    pub glow: Color32,
    /// Row height in multiples of the body text size.
    pub lines: f32,
}

/// What a backend with native glass draws under the overlay: the scrim, and
/// glass panes in egui points, back to front, that the overlay leaves unfilled.
#[derive(Default)]
pub struct OverlayBackdrop {
    pub scrim: Color32,
    pub panes: Vec<GlassPane>,
}

pub struct GlassPane {
    pub rect: egui::Rect,
    pub radius: f32,
    pub glass: NativeGlass,
}

impl OverlayBackdrop {
    /// Queues a pane under `rect` when the backend draws glass and the element
    /// asks for it, `behind` the panes queued so far for a container placed
    /// after its contents. Returns whether the element should leave its fill out.
    pub(super) fn place(
        backdrop: &mut Option<Self>,
        glass: Option<NativeGlass>,
        ui: &egui::Ui,
        rect: egui::Rect,
        radius: f32,
        behind: bool,
    ) -> bool {
        let (Some(backdrop), Some(glass)) = (backdrop, glass) else {
            return false;
        };
        if ui.is_visible() {
            let index = if behind { 0 } else { backdrop.panes.len() };
            backdrop.panes.insert(
                index,
                GlassPane {
                    rect,
                    radius,
                    glass,
                },
            );
        }
        true
    }
}

/// The look of host-drawn prompts and the loading card. The default is a Fluent dialog.
#[derive(Clone)]
pub struct OverlayStyle {
    pub scrim: Color32,
    pub surface: Color32,
    pub footer: Color32,
    pub border: Stroke,
    pub divider: Color32,
    pub shadow: Color32,
    pub rounding: f32,
    pub padding: f32,
    /// The widest the dialog grows; it narrows to fit the window.
    pub width: f32,
    /// Its `uppercase` also applies to choice names and button labels.
    pub title: OverlayText,
    pub body: OverlayText,
    pub centered: bool,
    pub title_underline: bool,
    pub accent: Color32,
    pub selection: Color32,
    pub selection_text: Color32,
    pub button: OverlayButton,
    pub primary: OverlayButton,
    pub focus_ring: Color32,
    pub button_rounding: f32,
    pub button_bar: bool,
    pub cancel_first: bool,
    /// Native glass under the dialog, replacing `surface` and `footer` where the backend draws it.
    pub glass: Option<NativeGlass>,
    pub choice: OverlayChoice,
}

impl Default for OverlayStyle {
    fn default() -> Self {
        let stroke = Color32::from_rgba_premultiplied(0x0f, 0x0f, 0x0f, 0x0f);
        let secondary = Color32::from_white_alpha(15);
        let accent = Color32::from_rgb(0x60, 0xcd, 0xff);
        Self {
            scrim: Color32::from_black_alpha(102),
            surface: Color32::from_rgb(0x2b, 0x2b, 0x2b),
            footer: Color32::from_rgb(0x20, 0x20, 0x20),
            border: Stroke::new(1.0_f32, stroke),
            divider: stroke,
            shadow: Color32::from_black_alpha(140),
            rounding: 8.0,
            padding: 24.0,
            width: 448.0,
            title: OverlayText {
                font: None,
                size: 20.0,
                color: Color32::WHITE,
                uppercase: false,
            },
            body: OverlayText {
                font: None,
                size: 14.0,
                color: Color32::from_rgb(0xc5, 0xc5, 0xc5),
                uppercase: false,
            },
            centered: false,
            title_underline: false,
            accent,
            selection: Color32::from_white_alpha(21),
            selection_text: Color32::WHITE,
            button: OverlayButton {
                fill: secondary,
                text: Color32::WHITE,
                stroke: Color32::from_white_alpha(24),
                focus_fill: secondary,
                focus_text: Color32::WHITE,
                gloss: Color32::TRANSPARENT,
                glow: Color32::TRANSPARENT,
                strong: false,
                glass: None,
            },
            primary: OverlayButton {
                fill: accent,
                text: Color32::BLACK,
                stroke: Color32::TRANSPARENT,
                focus_fill: accent,
                focus_text: Color32::BLACK,
                gloss: Color32::TRANSPARENT,
                glow: Color32::TRANSPARENT,
                strong: false,
                glass: None,
            },
            focus_ring: Color32::WHITE,
            button_rounding: 4.0,
            button_bar: false,
            cancel_first: false,
            glass: None,
            choice: OverlayChoice {
                rounding: 4.0,
                marker: true,
                badge: accent.gamma_multiply(0.35),
                hover: Color32::from_white_alpha(21).gamma_multiply(0.6),
                glow: Color32::TRANSPARENT,
                lines: 5.4,
            },
        }
    }
}

impl OverlayStyle {
    /// Clicks without taking egui's own keyboard focus, which the overlay tracks itself.
    pub const PRESS: egui::Sense = egui::Sense {
        click: true,
        drag: false,
        focusable: false,
    };

    /// Installs the theme's fonts, or the system UI font where the theme gave none.
    pub fn install_fonts(&self, context: &egui::Context) {
        let mut fonts = egui::FontDefinitions::default();
        let fallback = fonts.families[&FontFamily::Proportional].clone();
        let macos = cfg!(target_os = "macos");
        let android = cfg!(target_os = "android");
        let directory = if macos {
            Some(std::path::PathBuf::from("/System/Library/Fonts"))
        } else if android {
            Some(std::path::PathBuf::from("/system/fonts"))
        } else {
            std::env::var_os("WINDIR")
                .map(|windows| std::path::PathBuf::from(windows).join("Fonts"))
        };
        for (family, text, file) in [
            (
                PROMPT_FONT,
                &self.body,
                match (macos, android) {
                    (true, _) => "SFNS.ttf",
                    (_, true) => "Roboto-Regular.ttf",
                    _ => "segoeui.ttf",
                },
            ),
            (
                PROMPT_TITLE_FONT,
                &self.title,
                match (macos, android) {
                    (true, _) => "SFNS.ttf",
                    (_, true) => "Roboto-Regular.ttf",
                    _ => "seguisb.ttf",
                },
            ),
        ] {
            let mut names = fallback.clone();
            let bytes = text.font.clone().or_else(|| {
                directory
                    .as_ref()
                    .and_then(|directory| std::fs::read(directory.join(file)).ok())
            });
            if let Some(bytes) = bytes {
                fonts
                    .font_data
                    .insert(family.to_owned(), egui::FontData::from_owned(bytes));
                names.insert(0, family.to_owned());
            }
            fonts
                .families
                .insert(FontFamily::Name(family.into()), names);
        }
        if (macos || android) && fonts.font_data.contains_key(PROMPT_FONT) {
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, PROMPT_FONT.to_owned());
        }
        context.set_fonts(fonts);
    }

    pub(super) fn uses_glass(&self) -> bool {
        self.glass.is_some() || self.button.glass.is_some() || self.primary.glass.is_some()
    }

    pub(super) fn draw_scrim(
        &self,
        context: &egui::Context,
        id: &str,
        backdrop: &mut Option<OverlayBackdrop>,
    ) {
        let screen = context.screen_rect();
        let scrim = match backdrop {
            Some(backdrop) => {
                backdrop.scrim = self.scrim;
                Color32::TRANSPARENT
            }
            None => self.scrim,
        };
        egui::Area::new(egui::Id::new(id))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(context, |ui| {
                ui.painter().rect_filled(screen, 0.0, scrim);
                ui.allocate_rect(screen, egui::Sense::click_and_drag());
            });
    }

    pub(super) fn dialog(&self, glass: bool) -> egui::Frame {
        let (fill, shadow) = match glass {
            true => (Color32::TRANSPARENT, Color32::TRANSPARENT),
            false => (self.surface, self.shadow),
        };
        egui::Frame::none()
            .fill(fill)
            .rounding(self.rounding)
            .stroke(self.border)
            .shadow(egui::epaint::Shadow {
                offset: egui::vec2(0.0, 8.0),
                blur: 32.0,
                spread: 0.0,
                color: shadow,
            })
    }

    pub(super) fn glass_dialog(&self, backdrop: &Option<OverlayBackdrop>) -> bool {
        backdrop.is_some() && self.glass.is_some()
    }

    pub(super) fn draw_prompt(
        &self,
        context: &egui::Context,
        prompt: &mut OverlayPrompt,
        confirm_focused: bool,
        keys: bool,
        reveal_choice: bool,
        backdrop: &mut Option<OverlayBackdrop>,
    ) -> Option<PromptAction> {
        if let Some(panel) = &mut prompt.panel {
            let labels = (prompt.title.as_str(), prompt.cancel.as_str());
            return self.draw_panel(context, labels, panel.as_mut(), keys, backdrop);
        }
        self.draw_scrim(context, "polymer-prompt-scrim", backdrop);
        let glass = self.glass_dialog(backdrop);
        let mut action = context.input(|input| {
            keys.then(|| PromptAction::from_keys(input, false))
                .flatten()
        });
        let screen = context.screen_rect();
        let width = self.width.min(screen.width() - 48.0).max(280.0);
        let inner = width - 2.0 * self.padding;
        let align = if self.centered {
            egui::Align::Center
        } else {
            egui::Align::Min
        };
        egui::Area::new(egui::Id::new("polymer-prompt"))
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(context, |ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                let dialog = self.dialog(glass).show(ui, |ui| {
                    ui.set_width(width);
                    egui::Frame::none()
                        .inner_margin(egui::Margin::same(self.padding))
                        .show(ui, |ui| {
                            ui.set_width(inner);
                            ui.with_layout(egui::Layout::top_down(align), |ui| {
                                ui.label(self.title.rich(&prompt.title, PROMPT_TITLE_FONT));
                                ui.add_space(12.0);
                                if self.title_underline {
                                    let (rule, _) = ui.allocate_exact_size(
                                        egui::vec2(inner, 1.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().hline(
                                        rule.x_range(),
                                        rule.center().y,
                                        Stroke::new(1.0_f32, self.divider),
                                    );
                                    ui.add_space(12.0);
                                }
                                ui.label(self.body.rich(&prompt.message, PROMPT_FONT));
                            });
                            if let Some(index) = self.draw_choices(ui, prompt, inner, reveal_choice)
                            {
                                action = Some(PromptAction::Select(index));
                            }
                        });
                    if let Some(pressed) =
                        self.draw_footer(ui, prompt, confirm_focused, width, backdrop)
                    {
                        action = Some(pressed);
                    }
                });
                OverlayBackdrop::place(
                    backdrop,
                    self.glass,
                    ui,
                    dialog.response.rect,
                    self.rounding,
                    true,
                );
            });
        action
    }

    fn draw_footer(
        &self,
        ui: &mut egui::Ui,
        prompt: &OverlayPrompt,
        confirm_focused: bool,
        width: f32,
        backdrop: &mut Option<OverlayBackdrop>,
    ) -> Option<PromptAction> {
        let footer = match self.glass_dialog(backdrop) {
            true => Color32::TRANSPARENT,
            false => self.footer,
        };
        let (margin, gap, height) = if self.button_bar {
            (0.0, 0.0, self.body.size * 3.7)
        } else {
            (self.padding, 8.0, self.body.size * 2.3)
        };
        let inner = width - 2.0 * margin;
        let size = egui::vec2((inner - gap) / 2.0, height);
        let choosing = !prompt.choices.is_empty();
        let mut buttons = [
            (
                &self.primary,
                prompt.confirm.as_str(),
                confirm_focused || choosing,
                PromptAction::Confirm,
            ),
            (
                &self.button,
                prompt.cancel.as_str(),
                !confirm_focused && !choosing,
                PromptAction::Cancel,
            ),
        ];
        if self.cancel_first {
            buttons.reverse();
        }
        let mut action = None;
        let footer = egui::Frame::none()
            .fill(footer)
            .rounding(egui::Rounding {
                nw: 0.0,
                ne: 0.0,
                sw: self.rounding,
                se: self.rounding,
            })
            .inner_margin(egui::Margin::same(margin))
            .show(ui, |ui| {
                ui.set_width(inner);
                ui.spacing_mut().item_spacing.x = gap;
                ui.horizontal(|ui| {
                    for (button, text, focused, pressed) in buttons {
                        if self
                            .draw_button(ui, button, text, size, focused, backdrop)
                            .clicked()
                        {
                            action = Some(pressed);
                        }
                    }
                });
            });
        let rect = footer.response.rect;
        let divider = Stroke::new(1.0_f32, self.divider);
        ui.painter().hline(rect.x_range(), rect.top(), divider);
        if self.button_bar {
            ui.painter().vline(rect.center().x, rect.y_range(), divider);
        }
        action
    }

    pub fn draw_button(
        &self,
        ui: &mut egui::Ui,
        button: &OverlayButton,
        text: &str,
        size: egui::Vec2,
        focused: bool,
        backdrop: &mut Option<OverlayBackdrop>,
    ) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(size, Self::PRESS);
        let pressed = response.is_pointer_button_down_on();
        let rounding = if self.button_bar {
            0.0
        } else {
            self.button_rounding
        };
        let glass = OverlayBackdrop::place(backdrop, button.glass, ui, rect, rounding, false);
        let (fill, color) = match (focused, glass) {
            (true, _) => (button.focus_fill, button.focus_text),
            (false, true) => (Color32::TRANSPARENT, button.text),
            (false, false) => (button.fill, button.text),
        };
        let painter = ui.painter();
        painter.rect(rect, rounding, fill, Stroke::new(1.0_f32, button.stroke));
        let sheen = Sheen {
            painter,
            rect,
            rounding,
        };
        sheen.gloss(button.gloss);
        if focused {
            sheen.halo(button.glow);
        }
        if pressed || response.hovered() {
            let tint = if pressed { 0.16 } else { 0.08 };
            painter.rect_filled(rect, rounding, color.gamma_multiply(tint));
        }
        if focused && self.focus_ring.a() > 0 {
            let offset = if self.button_bar { -4.0 } else { 3.0 };
            painter.rect_stroke(
                rect.expand(offset),
                (rounding + offset).max(0.0),
                Stroke::new(2.0_f32, self.focus_ring),
            );
        }
        let family = if button.strong {
            PROMPT_TITLE_FONT
        } else {
            PROMPT_FONT
        };
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            self.title.text(text),
            FontId::new(self.body.size, FontFamily::Name(family.into())),
            color,
        );
        response
    }

    fn draw_choices(
        &self,
        ui: &mut egui::Ui,
        prompt: &OverlayPrompt,
        width: f32,
        reveal_choice: bool,
    ) -> Option<usize> {
        if prompt.choices.is_empty() {
            return None;
        }
        ui.add_space(16.0);
        let mut clicked = None;
        let screen = ui.ctx().screen_rect().height();
        egui::ScrollArea::vertical()
            .max_height((self.body.size * self.choice.lines * 4.0 + 12.0).min(screen * 0.5))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for (index, choice) in prompt.choices.iter().enumerate() {
                    let selected = index == prompt.selected;
                    let response = self.draw_choice(ui, choice, selected, width);
                    if selected && reveal_choice {
                        response.scroll_to_me(None);
                    }
                    if response.clicked() {
                        clicked = Some(index);
                    }
                }
            });
        clicked
    }

    fn draw_choice(
        &self,
        ui: &mut egui::Ui,
        choice: &PromptChoice,
        selected: bool,
        width: f32,
    ) -> egui::Response {
        let height = self.body.size * self.choice.lines;
        let (rect, response) = ui.allocate_exact_size(egui::vec2(width - 8.0, height), Self::PRESS);
        let fill = match (selected, response.hovered()) {
            (true, _) => self.selection,
            (false, true) => self.choice.hover,
            _ => Color32::TRANSPARENT,
        };
        let painter = ui.painter();
        painter.rect_filled(rect, self.choice.rounding, fill);
        if selected {
            self.draw_selection_glow(painter, rect);
        }
        if selected && self.choice.marker {
            let marker = egui::Rect::from_center_size(
                egui::pos2(rect.left() + 2.0, rect.center().y),
                egui::vec2(3.0, height * 0.21),
            );
            painter.rect_filled(marker, 1.5, self.accent);
        }
        let badge_size = height * 0.63;
        let badge = egui::Rect::from_min_size(
            rect.min + egui::vec2(14.0, (height - badge_size) / 2.0),
            egui::Vec2::splat(badge_size),
        );
        let (label, detail) = if selected {
            (self.selection_text, self.selection_text.gamma_multiply(0.8))
        } else {
            (self.title.color, self.body.color)
        };
        if !choice
            .icon
            .as_ref()
            .is_some_and(|icon| icon.paint(ui, badge))
        {
            self.draw_badge(painter, badge, &choice.label, label);
        }
        let left = badge.right() + 12.0;
        let lines = [
            (
                Some(self.title.text(&choice.label)),
                1.0,
                PROMPT_TITLE_FONT,
                label,
            ),
            (
                Some(self.body.text(&choice.detail)),
                -2.0,
                PROMPT_FONT,
                detail,
            ),
            (
                choice
                    .description
                    .as_deref()
                    .map(|text| self.body.text(text)),
                -2.0,
                PROMPT_FONT,
                detail,
            ),
        ];
        let mut top = rect.top() + height * 0.13;
        for (text, size, family, color) in lines {
            let Some(text) = text else { continue };
            let mut job = egui::text::LayoutJob::single_section(
                text,
                egui::TextFormat::simple(
                    FontId::new(self.body.size + size, FontFamily::Name(family.into())),
                    color,
                ),
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(rect.right() - left - 12.0);
            let galley = ui.fonts(|fonts| fonts.layout_job(job));
            let line = galley.size().y;
            ui.painter().galley(egui::pos2(left, top), galley, color);
            top += line + 2.0;
        }
        response
    }

    pub(super) fn draw_selection_glow(&self, painter: &egui::Painter, rect: egui::Rect) {
        Sheen {
            painter,
            rect,
            rounding: self.choice.rounding,
        }
        .edges(self.choice.glow);
    }

    /// A tile holding the initial of `label`.
    pub fn draw_badge(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        label: &str,
        color: Color32,
    ) {
        painter.rect_filled(rect, rect.height() * 0.2, self.choice.badge);
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            label.chars().next().unwrap_or('?').to_uppercase(),
            FontId::new(
                rect.height() * 0.46,
                FontFamily::Name(PROMPT_TITLE_FONT.into()),
            ),
            color,
        );
    }

    pub(super) fn draw_loading(
        &self,
        context: &egui::Context,
        message: &str,
        backdrop: &mut Option<OverlayBackdrop>,
    ) {
        self.draw_scrim(context, "polymer-loading-scrim", backdrop);
        let glass = self.glass_dialog(backdrop);
        egui::Area::new(egui::Id::new("polymer-loading"))
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(context, |ui| {
                let dialog = self
                    .dialog(glass)
                    .inner_margin(egui::Margin::same(self.padding))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 16.0;
                            ui.add(egui::Spinner::new().size(24.0).color(self.accent));
                            ui.label(
                                self.body
                                    .rich(message, PROMPT_FONT)
                                    .size(self.body.size + 2.0)
                                    .color(self.title.color),
                            );
                        });
                    });
                OverlayBackdrop::place(
                    backdrop,
                    self.glass,
                    ui,
                    dialog.response.rect,
                    self.rounding,
                    true,
                );
            });
    }
}
