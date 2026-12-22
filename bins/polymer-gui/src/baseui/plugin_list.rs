use super::{ACCENT, BaseUi, navigation::NavAction};
use eframe::egui::{self, Color32, CursorIcon, Margin, RichText, Rounding, Sense, Stroke, Vec2};
use parking_lot::Mutex;
use polymer_pluginhost::packages::{
    PackageAction, PackageListing, PackageManager, PreparedRelease,
};
use std::sync::Arc;

const WARNING: Color32 = Color32::from_rgb(255, 196, 77);

#[derive(Default)]
struct PluginListState {
    packages: Arc<Vec<PackageListing>>,
    working: Option<String>,
    message: Option<String>,
    /// A release waiting for the user to allow the permissions it adds.
    pending: Option<PreparedRelease>,
    changed: bool,
    scroll: bool,
}

#[derive(Clone, PartialEq)]
enum Item {
    UpdateAll,
    Package(String),
    Action(String, PackageAction),
    Allow(String),
    Deny(String),
}

impl Item {
    fn label(&self) -> &'static str {
        match self {
            Self::UpdateAll => "Update all",
            Self::Package(_) => "",
            Self::Action(_, action) => action.label(),
            Self::Allow(_) => "Allow and install",
            Self::Deny(_) => "Cancel",
        }
    }
}

enum Change {
    Refresh,
    UpdateAll,
    Apply(String, PackageAction),
    Install(Box<PreparedRelease>),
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

    fn start(&self, ctx: &egui::Context, working: String, change: Change) {
        {
            let mut state = self.state.lock();
            state.working = Some(working);
            state.message = None;
            state.pending = None;
        }
        let changed = !matches!(change, Change::Refresh);
        let (manager, state, ctx) = (self.manager.clone(), self.state.clone(), ctx.clone());
        self.runtime.spawn(async move {
            let result = match change {
                Change::Refresh => manager.refresh().await.map(|()| None),
                Change::UpdateAll => manager.update().await.map(|_| None),
                Change::Apply(id, action) => manager.apply(&id, action).await,
                Change::Install(release) => manager.install(*release).await.map(|()| None),
            };
            let packages = manager.list().await;
            let mut state = state.lock();
            match result {
                Ok(pending) => state.pending = pending,
                Err(error) => state.message = Some(error.to_string()),
            }
            match packages {
                Ok(packages) => state.packages = Arc::new(packages),
                Err(error) => state.message = Some(error.to_string()),
            }
            state.changed |= changed;
            state.scroll = changed;
            state.working = None;
            drop(state);
            ctx.request_repaint();
        });
    }

    fn items(&self, packages: &[PackageListing], pending: Option<&str>) -> Vec<Item> {
        let updates = packages.iter().any(PackageListing::updates_unattended);
        updates
            .then_some(Item::UpdateAll)
            .into_iter()
            .chain(packages.iter().flat_map(|package| {
                std::iter::once(Item::Package(package.id.clone()))
                    .chain(self.buttons(package, pending))
            }))
            .collect()
    }

    /// The buttons shown under a plugin's row.
    fn buttons(&self, package: &PackageListing, pending: Option<&str>) -> Vec<Item> {
        let id = &package.id;
        if pending == Some(id) {
            return vec![Item::Allow(id.clone()), Item::Deny(id.clone())];
        }
        if self.expanded.as_ref() != Some(id) {
            return Vec::new();
        }
        package
            .actions()
            .into_iter()
            .map(|action| Item::Action(id.clone(), action))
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
        if self.busy() && !matches!(item, Item::Package(_)) {
            return;
        }
        match item {
            Item::UpdateAll => {
                self.start(
                    ctx,
                    "Updating plugins\u{2026}".to_owned(),
                    Change::UpdateAll,
                );
            }
            Item::Allow(id) => {
                let Some(release) = self.state.lock().pending.take() else {
                    return;
                };
                self.focus = Some(Item::Package(id));
                let working = format!("Installing {}\u{2026}", release.listing.name);
                self.start(ctx, working, Change::Install(Box::new(release)));
            }
            Item::Deny(id) => {
                self.focus = Some(Item::Package(id));
                self.state.lock().pending = None;
            }
            Item::Package(id) => {
                self.focus = Some(Item::Package(id.clone()));
                self.expanded = (self.expanded.as_ref() != Some(&id)).then_some(id);
                self.reveal = true;
            }
            Item::Action(id, action) => {
                let name = packages
                    .iter()
                    .find(|package| package.id == id)
                    .map_or(id.as_str(), |package| package.name.as_str());
                let working = format!("{} {name}\u{2026}", action.progress());
                self.focus = Some(Item::Package(id.clone()));
                self.expanded = None;
                self.start(ctx, working, Change::Apply(id, action));
            }
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, actions: &[NavAction]) {
        if !std::mem::replace(&mut self.refreshed, true) {
            self.start(
                ui.ctx(),
                "Looking for plugins\u{2026}".to_owned(),
                Change::Refresh,
            );
        }
        self.show_status(ui);
        let (packages, pending) = {
            let state = self.state.lock();
            let pending = state
                .pending
                .as_ref()
                .map(|release| (release.listing.id.clone(), release.permission_request()));
            (state.packages.clone(), pending)
        };
        let pending_id = pending.as_ref().map(|(id, _)| id.as_str());
        let items = self.items(&packages, pending_id);
        let previous = self.focus.clone();
        let mut activated = self.navigate(&items, actions);
        let focused = self.focus.clone();
        let changed = std::mem::take(&mut self.state.lock().scroll);
        let navigated = changed || focused != previous;
        let reveal = std::mem::take(&mut self.reveal);
        for item in &items {
            let focus = focused.as_ref() == Some(item);
            let mut visible = navigated && focus;
            let response = if let Item::Package(id) = item {
                let Some(package) = packages.iter().find(|package| package.id == *id) else {
                    continue;
                };
                let response = Self::row(ui, package, focus);
                if let Some((_, request)) = pending.as_ref().filter(|(asking, _)| asking == id) {
                    ui.label(RichText::new(request).size(13.0).color(WARNING));
                }
                response
            } else {
                visible |= reveal && *item != Item::UpdateAll
                    || changed && matches!(item, Item::Allow(_) | Item::Deny(_));
                Self::button(ui, item.label(), focus)
            };
            if visible {
                response.scroll_to_me(None);
            }
            if response.clicked() {
                activated = Some(item.clone());
            }
        }
        if let Some(item) = activated {
            self.activate(ui.ctx(), &packages, item);
        }
    }

    fn show_status(&self, ui: &mut egui::Ui) {
        let (busy, status) = {
            let state = self.state.lock();
            let status = state.working.clone().or_else(|| state.message.clone());
            (state.working.is_some(), status)
        };
        let Some(status) = status else { return };
        ui.horizontal(|ui| {
            if busy {
                ui.add(egui::Spinner::new().size(14.0).color(ACCENT));
            }
            ui.label(
                RichText::new(status)
                    .size(12.0)
                    .color(Color32::from_white_alpha(190)),
            );
        });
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
            let color = match (package.updatable(), package.new_permissions.is_empty()) {
                (true, true) => ACCENT,
                (true, false) => WARNING,
                (false, _) => muted,
            };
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
