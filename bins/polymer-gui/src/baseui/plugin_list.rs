use super::{ACCENT, BaseUi, navigation::NavAction};
use eframe::egui::{self, Color32, CursorIcon, Margin, RichText, Rounding, Sense, Stroke, Vec2};
use parking_lot::Mutex;
use polymer_pluginhost::packages::{PackageAction, PackageListing, PackageManager};
use std::sync::Arc;

#[derive(Default)]
struct PluginListState {
    packages: Arc<Vec<PackageListing>>,
    working: Option<String>,
    message: Option<String>,
    changed: bool,
    scroll: bool,
}

#[derive(Clone, PartialEq)]
enum Item {
    Package(String),
    Action(String, PackageAction),
}

pub(super) struct PluginList {
    manager: PackageManager,
    runtime: tokio::runtime::Handle,
    state: Arc<Mutex<PluginListState>>,
    focus: Option<Item>,
    expanded: Option<String>,
    reveal: bool,
    refreshed: bool,
}

impl PluginList {
    pub(super) fn new(manager: PackageManager, runtime: tokio::runtime::Handle) -> Self {
        Self {
            manager,
            runtime,
            state: Arc::default(),
            focus: None,
            expanded: None,
            reveal: false,
            refreshed: false,
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.state.lock().working.is_some()
    }

    /// Whether plugins were installed or removed since the last call.
    pub(super) fn take_changed(&self) -> bool {
        std::mem::take(&mut self.state.lock().changed)
    }

    fn start(&self, ctx: &egui::Context, working: String, change: Option<(String, PackageAction)>) {
        {
            let mut state = self.state.lock();
            state.working = Some(working);
            state.message = None;
        }
        let (manager, state, ctx) = (self.manager.clone(), self.state.clone(), ctx.clone());
        self.runtime.spawn(async move {
            let result = match &change {
                Some((id, action)) => manager.apply(id, *action).await,
                None => manager.refresh().await,
            };
            let packages = manager.list().await;
            let mut state = state.lock();
            state.message = result.err().map(|error| error.to_string());
            match packages {
                Ok(packages) => state.packages = Arc::new(packages),
                Err(error) => state.message = Some(error.to_string()),
            }
            state.changed |= change.is_some();
            state.scroll = change.is_some();
            state.working = None;
            drop(state);
            ctx.request_repaint();
        });
    }

    fn items(&self, packages: &[PackageListing]) -> Vec<Item> {
        packages
            .iter()
            .flat_map(|package| {
                let actions = if self.expanded.as_ref() == Some(&package.id) {
                    package.actions()
                } else {
                    Vec::new()
                };
                std::iter::once(Item::Package(package.id.clone())).chain(
                    actions
                        .into_iter()
                        .map(|action| Item::Action(package.id.clone(), action)),
                )
            })
            .collect()
    }

    fn navigate(&mut self, items: &[Item], actions: &[NavAction]) -> Option<Item> {
        let mut focus = items
            .iter()
            .position(|item| self.focus.as_ref() == Some(item))
            .unwrap_or(0);
        let mut confirmed = None;
        for action in actions {
            match action {
                NavAction::Up => focus = focus.saturating_sub(1),
                NavAction::Down => focus = (focus + 1).min(items.len().saturating_sub(1)),
                NavAction::Confirm => confirmed = items.get(focus).cloned(),
                _ => {}
            }
        }
        self.focus = items.get(focus).cloned();
        confirmed
    }

    fn activate(&mut self, ctx: &egui::Context, packages: &[PackageListing], item: Item) {
        match item {
            Item::Package(id) => {
                self.focus = Some(Item::Package(id.clone()));
                self.expanded = (self.expanded.as_ref() != Some(&id)).then_some(id);
                self.reveal = true;
            }
            Item::Action(id, action) => {
                if self.busy() {
                    return;
                }
                let name = packages
                    .iter()
                    .find(|package| package.id == id)
                    .map_or(id.as_str(), |package| package.name.as_str());
                let working = format!("{} {name}\u{2026}", action.progress());
                self.focus = Some(Item::Package(id.clone()));
                self.expanded = None;
                self.start(ctx, working, Some((id, action)));
            }
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, actions: &[NavAction]) {
        if !std::mem::replace(&mut self.refreshed, true) {
            self.start(ui.ctx(), "Looking for plugins\u{2026}".to_owned(), None);
        }
        let (packages, status) = {
            let state = self.state.lock();
            let status = state.working.clone().or_else(|| state.message.clone());
            (state.packages.clone(), status)
        };
        if let Some(status) = status {
            ui.horizontal(|ui| {
                if self.busy() {
                    ui.add(egui::Spinner::new().size(14.0).color(ACCENT));
                }
                ui.label(
                    RichText::new(status)
                        .size(12.0)
                        .color(Color32::from_white_alpha(190)),
                );
            });
        }
        let items = self.items(&packages);
        let previous = self.focus.clone();
        let mut activated = self.navigate(&items, actions);
        let focused = self.focus.clone();
        let changed = std::mem::take(&mut self.state.lock().scroll);
        let navigated = changed || focused != previous;
        let reveal = std::mem::take(&mut self.reveal);
        for package in packages.iter() {
            let row = Item::Package(package.id.clone());
            let focus = focused.as_ref() == Some(&row);
            let response = Self::row(ui, package, focus);
            if navigated && focus {
                response.scroll_to_me(None);
            }
            if response.clicked() {
                activated = Some(row);
            }
            if self.expanded.as_ref() != Some(&package.id) {
                continue;
            }
            for action in package.actions() {
                let item = Item::Action(package.id.clone(), action);
                let focus = focused.as_ref() == Some(&item);
                let response = Self::button(ui, action.label(), focus);
                if reveal || navigated && focus {
                    response.scroll_to_me(None);
                }
                if response.clicked() {
                    activated = Some(item);
                }
            }
        }
        if let Some(item) = activated {
            self.activate(ui.ctx(), &packages, item);
        }
    }

    fn row(ui: &mut egui::Ui, package: &PackageListing, focused: bool) -> egui::Response {
        let muted = Color32::from_white_alpha(130);
        let mut frame = BaseUi::card_frame(8.0, Margin::symmetric(10.0, 6.0));
        if focused {
            frame = frame
                .fill(Color32::from_white_alpha(28))
                .stroke(Stroke::new(2.0_f32, Color32::WHITE));
        }
        let shown = frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.style_mut().interaction.selectable_labels = false;
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(
                RichText::new(&package.name)
                    .size(14.0)
                    .color(Color32::WHITE),
            );
            let status = format!("{} \u{b7} {}", package.class, package.status());
            let color = if package.updatable() { ACCENT } else { muted };
            ui.label(RichText::new(status).size(11.0).color(color));
            if let Some(description) = &package.description {
                ui.label(RichText::new(description).size(11.0).color(muted));
            }
        });
        let response = ui.interact(
            shown.response.rect,
            ui.id().with(&package.id),
            Sense::click(),
        );
        response.on_hover_cursor(CursorIcon::PointingHand)
    }

    fn button(ui: &mut egui::Ui, label: &str, focused: bool) -> egui::Response {
        let stroke = if focused {
            Stroke::new(2.0_f32, Color32::WHITE)
        } else {
            Stroke::new(1.0_f32, ACCENT)
        };
        ui.add(
            egui::Button::new(RichText::new(label).size(13.0).color(Color32::WHITE))
                .fill(ACCENT.gamma_multiply(0.5))
                .stroke(stroke)
                .rounding(Rounding::same(8.0))
                .min_size(Vec2::new(ui.available_width(), 30.0)),
        )
    }
}
