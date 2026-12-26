use super::{
    OverlayBackdrop, OverlayStyle, PromptAction,
    prompt::{PROMPT_FONT, PROMPT_TITLE_FONT},
};
use egui::{Color32, FontFamily, FontId, Stroke};

/// The contents of a prompt the user works in until they are done.
pub trait OverlayPanel: Send {
    /// Handles a key or controller button, and returns whether the user is done.
    fn act(&mut self, context: &egui::Context, action: PromptAction) -> bool;

    /// Whether typed characters go to a text field.
    fn typing(&self) -> bool;

    fn draw(
        &mut self,
        ui: &mut egui::Ui,
        style: &OverlayStyle,
        backdrop: &mut Option<OverlayBackdrop>,
    );
}

impl OverlayStyle {
    pub(super) fn draw_panel(
        &self,
        context: &egui::Context,
        (title, done): (&str, &str),
        panel: &mut dyn OverlayPanel,
        keys: bool,
        backdrop: &mut Option<OverlayBackdrop>,
    ) -> Option<PromptAction> {
        let key = context.input(|input| {
            keys.then(|| PromptAction::from_keys(input, panel.typing()))
                .flatten()
        });
        let mut action = key
            .is_some_and(|key| panel.act(context, key))
            .then_some(PromptAction::Confirm);
        self.draw_scrim(context, "polymer-panel-scrim", backdrop);
        let limit = context.screen_rect().size() - egui::Vec2::splat(48.0);
        let size = (egui::vec2(64.0, 42.0) * self.body.size).min(limit);
        let glass = self.glass_dialog(backdrop);
        egui::Area::new(egui::Id::new("polymer-panel"))
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(context, |ui| {
                let dialog = self
                    .dialog(glass)
                    .inner_margin(egui::Margin::same(self.padding))
                    .show(ui, |ui| {
                        let inner = size - egui::Vec2::splat(2.0 * self.padding);
                        ui.set_min_size(inner);
                        ui.set_max_size(inner);
                        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                        let button = egui::vec2(self.body.size * 6.0, self.button_height());
                        ui.horizontal(|ui| {
                            ui.label(self.title.rich(title, PROMPT_TITLE_FONT));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if self
                                        .draw_button(
                                            ui,
                                            &self.button,
                                            done,
                                            button,
                                            false,
                                            backdrop,
                                        )
                                        .clicked()
                                    {
                                        action = Some(PromptAction::Confirm);
                                    }
                                },
                            );
                        });
                        ui.add_space(self.body.size);
                        panel.draw(ui, self, backdrop);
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

    pub fn button_height(&self) -> f32 {
        self.body.size * 2.3
    }

    pub fn heading(&self, text: &str) -> egui::RichText {
        self.title.rich(text, PROMPT_TITLE_FONT)
    }

    pub fn paragraph(&self, text: &str) -> egui::RichText {
        self.body.rich(text, PROMPT_FONT)
    }

    /// A color for text that needs attention, readable on the dialog's surface.
    pub fn caution(&self) -> Color32 {
        if egui::Rgba::from(self.title.color).intensity() > 0.3 {
            Color32::from_rgb(255, 196, 77)
        } else {
            Color32::from_rgb(157, 93, 0)
        }
    }

    pub fn draw_search(&self, ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
        let id = ui.id().with(hint);
        let stroke = if ui.memory(|memory| memory.has_focus(id)) {
            Stroke::new(2.0_f32, self.accent)
        } else {
            Stroke::new(1.0_f32, self.body.color.gamma_multiply(0.4))
        };
        let visuals = ui.visuals_mut();
        visuals.text_cursor.stroke.color = self.title.color;
        visuals.selection.bg_fill = self.accent.gamma_multiply(0.5);
        egui::Frame::none()
            .fill(self.button.fill)
            .rounding(self.choice.rounding)
            .stroke(stroke)
            .inner_margin(egui::Margin::symmetric(
                self.body.size * 0.7,
                self.body.size * 0.45,
            ))
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::singleline(text)
                        .id(id)
                        .frame(false)
                        .margin(egui::Margin::ZERO)
                        .desired_width(f32::INFINITY)
                        .font(FontId::new(
                            self.body.size,
                            FontFamily::Name(PROMPT_FONT.into()),
                        ))
                        .text_color(self.title.color)
                        .hint_text(self.paragraph(hint)),
                )
            })
            .inner
    }

    /// A list row of a name over a line of detail. `selected` rows are highlighted, and more so
    /// while the list is `focused`.
    pub fn draw_row(
        &self,
        ui: &mut egui::Ui,
        label: &str,
        (detail, color): (&str, Color32),
        selected: bool,
        focused: bool,
    ) -> egui::Response {
        let body = self.body.size;
        let size = egui::vec2(ui.available_width(), body * 3.3);
        let (rect, response) = ui.allocate_exact_size(size, Self::PRESS);
        let active = selected && focused;
        let fill = match (active, selected || response.hovered()) {
            (true, _) => self.selection,
            (false, true) => self.choice.hover,
            _ => Color32::TRANSPARENT,
        };
        let painter = ui.painter();
        painter.rect_filled(rect, self.choice.rounding, fill);
        if active {
            self.draw_selection_glow(painter, rect);
        }
        if selected && self.choice.marker {
            let marker = egui::Rect::from_center_size(
                egui::pos2(rect.left() + 2.0, rect.center().y),
                egui::vec2(3.0, rect.height() * 0.4),
            );
            painter.rect_filled(marker, 1.5, self.accent);
        }
        let (title, color) = if active {
            (self.selection_text, self.selection_text.gamma_multiply(0.8))
        } else {
            (self.title.color, color)
        };
        let left = rect.left() + body * 0.9;
        let mut top = rect.top() + body * 0.35;
        for (text, size, family, color) in [
            (self.title.text(label), body, PROMPT_TITLE_FONT, title),
            (self.body.text(detail), body - 2.0, PROMPT_FONT, color),
        ] {
            let mut job = egui::text::LayoutJob::simple_singleline(
                text,
                FontId::new(size, FontFamily::Name(family.into())),
                color,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(rect.right() - left - 8.0);
            let galley = ui.fonts(|fonts| fonts.layout_job(job));
            let height = galley.size().y;
            ui.painter().galley(egui::pos2(left, top), galley, color);
            top += height + 1.0;
        }
        response
    }
}
