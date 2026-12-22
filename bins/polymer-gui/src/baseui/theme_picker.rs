use super::{ACCENT, navigation::NavAction, palette::Palette};
use crate::theme::ThemeCatalog;
use eframe::egui::{self, Align2, CursorIcon, FontId, Rounding, Sense, Stroke, Vec2};
use polymer_composition::overlay::OverlayIcon;
use polymer_pluginhost::{loading::PluginRegistry, theme::ThemePluginInstance};

const CARD_HEIGHT: f32 = 84.0;
const BADGE_SIZE: f32 = 52.0;

struct ThemeCard {
    id: String,
    version: String,
    name: String,
    author: Option<String>,
    description: Option<String>,
    icon: Option<OverlayIcon>,
}

impl ThemeCard {
    fn new(theme: &dyn ThemePluginInstance) -> Self {
        let meta = theme.meta();
        Self {
            id: theme.id().to_owned(),
            version: theme.version().to_owned(),
            name: meta.name.clone().unwrap_or_else(|| theme.id().to_owned()),
            author: meta.author.clone(),
            description: meta.description.clone(),
            icon: ThemeCatalog::icon(theme),
        }
    }

    fn paint(&self, ui: &mut egui::Ui, current: bool, focused: bool) -> egui::Response {
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), CARD_HEIGHT), Sense::click());
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let palette = Palette::CURRENT;
        let fill = if focused { palette.surface_focused } else { palette.surface };
        let stroke = if focused {
            Stroke::new(2.0_f32, palette.focus)
        } else if current {
            Stroke::new(1.5_f32, ACCENT)
        } else {
            Stroke::new(1.0_f32, palette.outline)
        };
        let painter = ui.painter();
        painter.rect(rect, Rounding::same(palette.card_rounding), fill, stroke);

        let badge = egui::Rect::from_min_size(
            rect.min + Vec2::splat((CARD_HEIGHT - BADGE_SIZE) / 2.0),
            Vec2::splat(BADGE_SIZE),
        );
        if !self.icon.as_ref().is_some_and(|icon| icon.paint(ui, badge)) {
            painter.rect_filled(badge, Rounding::same(palette.badge_rounding), palette.badge);
            painter.text(
                badge.center(),
                Align2::CENTER_CENTER,
                self.name.chars().next().unwrap_or('?').to_uppercase(),
                FontId::proportional(26.0),
                palette.text,
            );
        }

        let text_x = badge.right() + 12.0;
        let mut y = rect.top() + 14.0;
        let lines = [
            (
                self.name.clone(),
                FontId::proportional(16.0),
                palette.text,
            ),
            (
                format!("{} · v{}", self.id, self.version),
                FontId::proportional(12.0),
                palette.text_tertiary,
            ),
            (
                self.author.as_ref().map_or_else(
                    || "Unknown author".to_owned(),
                    |author| format!("by {author}"),
                ),
                FontId::proportional(12.0),
                palette.text_secondary,
            ),
            (
                self.description.clone().unwrap_or_default(),
                FontId::proportional(11.0),
                palette.text_muted,
            ),
        ];
        for (text, font, color) in lines {
            let galley = painter.layout_no_wrap(text, font, color);
            let height = galley.size().y;
            painter.galley(egui::pos2(text_x, y), galley, color);
            y += height + 2.0;
        }
        response
    }
}

pub(super) struct ThemePicker {
    cards: Vec<ThemeCard>,
    current: String,
    focus: usize,
}

impl ThemePicker {
    pub(super) fn new(plugins: &PluginRegistry, current: String) -> Self {
        let cards: Vec<ThemeCard> = plugins
            .plugins::<dyn ThemePluginInstance>()
            .iter()
            .map(|theme| ThemeCard::new(theme.as_ref()))
            .collect();
        let focus = cards
            .iter()
            .position(|card| card.id == current)
            .unwrap_or(0);
        Self {
            cards,
            current,
            focus,
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, actions: &[NavAction]) -> Option<String> {
        let last = self.cards.len().saturating_sub(1);
        let mut chosen = None;
        let previous = self.focus;
        for action in actions {
            match action {
                NavAction::Up => self.focus = self.focus.saturating_sub(1),
                NavAction::Down => self.focus = (self.focus + 1).min(last),
                NavAction::Confirm => {
                    chosen = self.cards.get(self.focus).map(|card| card.id.clone())
                }
                _ => {}
            }
        }
        let navigated = self.focus != previous;
        let pointer_moved = ui.input(|input| input.pointer.delta() != Vec2::ZERO);
        for (index, card) in self.cards.iter().enumerate() {
            let response = card.paint(ui, card.id == self.current, index == self.focus);
            if navigated && index == self.focus {
                response.scroll_to_me(None);
            }
            if pointer_moved && response.hovered() {
                self.focus = index;
            }
            if response.clicked() {
                chosen = Some(card.id.clone());
            }
        }
        chosen
    }
}
