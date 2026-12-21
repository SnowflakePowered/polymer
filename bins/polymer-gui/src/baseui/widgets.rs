use super::{ACCENT, BaseUi};
use eframe::egui::{
    self, Align, Color32, CursorIcon, FontId, Margin, RichText, Rounding, Sense, Shape, Stroke,
    Vec2, pos2, text::LayoutJob,
};

const TILE_SIZE: Vec2 = Vec2::new(104.0, 116.0);

pub(super) struct Widgets;

impl Widgets {
    pub(super) const ERROR: Color32 = Color32::from_rgb(255, 140, 130);
    const READY: Color32 = Color32::from_rgb(120, 220, 150);

    pub(super) fn button(ui: &mut egui::Ui, label: &str, enabled: bool, focused: bool) -> bool {
        let stroke = if focused {
            Stroke::new(2.0_f32, Color32::WHITE)
        } else {
            Stroke::new(1.5_f32, ACCENT)
        };
        let button = egui::Button::new(RichText::new(label).size(15.0).color(Color32::WHITE))
            .fill(ACCENT.gamma_multiply(0.6))
            .stroke(stroke)
            .rounding(Rounding::same(8.0))
            .min_size(Vec2::new(ui.available_width(), 40.0));
        ui.add_enabled(enabled, button).clicked()
    }

    pub(super) fn adapter_tile(
        ui: &mut egui::Ui,
        name: &str,
        selected: bool,
        assigned: bool,
    ) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(TILE_SIZE, Sense::click());
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let stroke = if selected {
            Stroke::new(2.0_f32, Color32::WHITE)
        } else {
            Stroke::new(1.0_f32, Color32::from_white_alpha(24))
        };
        let icon = if assigned { ACCENT } else { Color32::WHITE };
        let (width, height) = (7.0, 14.0);
        let center = rect.center_top() + Vec2::new(0.0, 36.0);
        let rune = [
            (-width, -height / 2.0),
            (width, height / 2.0),
            (0.0, height),
            (0.0, -height),
            (width, -height / 2.0),
            (-width, height / 2.0),
        ]
        .map(|(x, y)| center + Vec2::new(x, y));
        let mut job = LayoutJob::simple(
            name.to_owned(),
            FontId::proportional(12.0),
            Color32::from_white_alpha(220),
            rect.width() - 16.0,
        );
        job.halign = Align::Center;
        job.wrap.max_rows = 3;
        let galley = ui.fonts(|fonts| fonts.layout_job(job));
        let painter = ui.painter();
        painter.rect(
            rect,
            Rounding::same(10.0),
            Color32::from_white_alpha(if selected { 28 } else { 16 }),
            stroke,
        );
        painter.add(Shape::line(rune.to_vec(), Stroke::new(2.5_f32, icon)));
        painter.galley(
            pos2(rect.center().x, rect.top() + 64.0),
            galley,
            Color32::WHITE,
        );
        response
    }

    pub(super) fn readiness(
        ui: &mut egui::Ui,
        low_energy: Result<&str, &str>,
        classic: Result<&str, &str>,
    ) {
        let ready = low_energy.is_ok() && classic.is_ok();
        BaseUi::card_frame(10.0, Margin::same(12.0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (title, color) = if ready {
                ("Ready", Self::READY)
            } else {
                ("Not ready", Self::ERROR)
            };
            ui.label(RichText::new(title).size(16.0).color(color));
            for (role, status) in [("Bluetooth LE", low_energy), ("Bluetooth Classic", classic)] {
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                    let color = if status.is_ok() {
                        Self::READY
                    } else {
                        Self::ERROR
                    };
                    ui.painter().circle_filled(dot.center(), 4.0, color);
                    ui.label(RichText::new(role).color(Color32::WHITE));
                    let (Ok(detail) | Err(detail)) = status;
                    ui.label(
                        RichText::new(detail)
                            .size(12.0)
                            .color(Color32::from_white_alpha(160)),
                    );
                });
            }
        });
    }
}
