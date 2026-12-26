use super::navigation::NavAction;
use dashmap::DashMap;
use eframe::egui::{self, Align, Layout, RichText, ScrollArea, Sense, UiBuilder, Vec2};
use parking_lot::Mutex;
use polymer_composition::overlay::{OverlayBackdrop, OverlayPanel, OverlayStyle, PromptAction};
use polymer_pluginhost::packages::{
    PackageAction, PackageIcon, PackageListing, PackageManager, PackageProgress, PreparedRelease,
};
use std::sync::Arc;

#[derive(Default)]
struct PluginListState {
    packages: Arc<Vec<PackageListing>>,
    working: Option<String>,
    progress: Option<PackageProgress>,
    message: Option<String>,
    /// A release waiting for the user to allow the permissions it adds.
    pending: Option<PreparedRelease>,
    /// Whether `pending` has yet to be brought to the user's attention.
    asking: bool,
    changed: bool,
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Tab {
    All,
    Class(&'static str),
    Resources(String),
}

impl Tab {
    fn available(packages: &[PackageListing]) -> Vec<(Self, &str)> {
        let classes = [
            ("emulator", "Emulators"),
            ("platform", "Platforms"),
            ("theme", "Themes"),
            ("scraper", "Scrapers"),
            ("service", "Services"),
            ("migration", "Import"),
        ];
        let mut tabs = vec![(Self::All, "All")];
        for (class, title) in classes {
            if packages.iter().any(|row| row.class == class) {
                tabs.push((Self::Class(class), title));
            }
        }
        let mut owners = packages
            .iter()
            .filter(|row| row.has_resources)
            .collect::<Vec<_>>();
        owners.sort_by_cached_key(|row| row.name.to_lowercase());
        tabs.extend(
            owners
                .into_iter()
                .map(|row| (Self::Resources(row.id.clone()), row.name.as_str())),
        );
        tabs
    }

    fn includes(&self, row: &PackageListing) -> bool {
        match self {
            Self::All => row.owner.is_none(),
            Self::Class(class) => row.class == *class,
            Self::Resources(owner) => row.owner.as_ref() == Some(owner),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Tabs,
    Search,
    Tools(usize),
    List,
    Buttons(usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Button {
    Resources,
    Allow,
    Deny,
    Apply(PackageAction),
}

impl Button {
    fn label(self) -> &'static str {
        match self {
            Self::Resources => "Manage resources",
            Self::Allow => "Allow and install",
            Self::Deny => "Cancel",
            Self::Apply(action) => action.label(),
        }
    }

    fn primary(self) -> bool {
        matches!(
            self,
            Self::Allow | Self::Apply(PackageAction::Install | PackageAction::Update)
        )
    }
}

#[derive(Clone, Copy)]
enum Tool {
    Plugin,
    Zip,
    Folder,
    UpdateAll,
}

impl Tool {
    fn label(self) -> &'static str {
        match self {
            Self::Plugin => "Import signed plugin",
            Self::Zip => "Import from ZIP",
            Self::Folder => "Import from folder",
            Self::UpdateAll => "Update all",
        }
    }

    async fn run(
        self,
        manager: &PackageManager,
        owner: Option<String>,
    ) -> Result<Option<PreparedRelease>, polymer_pluginhost::packages::PackageManagerError> {
        if matches!(self, Self::UpdateAll) {
            return manager.update().await.map(|_| None);
        }
        #[cfg(target_os = "android")]
        let path = {
            let kind = if matches!(self, Self::Folder) {
                "directory"
            } else {
                "open"
            };
            crate::android::Activity::pick(kind, false, None)
                .await?
                .into_iter()
                .next()
                .map(std::path::PathBuf::from)
        };
        #[cfg(not(target_os = "android"))]
        let path = {
            let dialog = rfd::AsyncFileDialog::new();
            let picked = match self {
                Self::Plugin => {
                    dialog
                        .add_filter("Signed Polymer plugin", &["asar"])
                        .pick_file()
                        .await
                }
                Self::Zip => dialog.add_filter("ZIP archive", &["zip"]).pick_file().await,
                Self::Folder => dialog.pick_folder().await,
                Self::UpdateAll => unreachable!(),
            };
            picked.map(|file| file.path().to_owned())
        };
        let Some(path) = path else { return Ok(None) };
        if let Some(owner) = owner {
            manager.import_resource(&owner, path, false, false).await?;
            Ok(None)
        } else {
            manager.prepare_archive(path).await.map(Some)
        }
    }
}

enum Change {
    Refresh,
    Tool(Tool, Option<String>),
    Apply(Box<PackageListing>, PackageAction),
    Install(Box<PreparedRelease>),
}

impl Change {
    fn progress(&self) -> String {
        match self {
            Self::Refresh => "Looking for plugins and resources\u{2026}".to_owned(),
            Self::Tool(Tool::UpdateAll, _) => "Updating plugins and resources\u{2026}".to_owned(),
            Self::Tool(tool, _) => tool.label().to_owned(),
            Self::Apply(package, action) => {
                format!("{} {}\u{2026}", action.progress(), package.name)
            }
            Self::Install(release) => format!("Installing {}\u{2026}", release.listing.name),
        }
    }

    fn outcome(&self) -> Option<String> {
        let (name, class, action) = match self {
            Self::Refresh => return None,
            Self::Tool(Tool::UpdateAll, _) => {
                return Some("Updates that ask for no new permissions are installed.".to_owned());
            }
            Self::Tool(_, _) => return None,
            Self::Apply(package, action) => (&package.name, &package.class, *action),
            Self::Install(release) if release.update => (
                &release.listing.name,
                &release.listing.class,
                PackageAction::Update,
            ),
            Self::Install(release) => (
                &release.listing.name,
                &release.listing.class,
                PackageAction::Install,
            ),
        };
        Some(match action {
            PackageAction::Install => format!("{name} is installed."),
            PackageAction::Update if class == "theme" => {
                format!("{name} is updated. A theme in use changes the next time it loads.")
            }
            PackageAction::Update => format!("{name} is updated."),
            PackageAction::EnableAutoUpdate => format!("{name} updates automatically."),
            PackageAction::DisableAutoUpdate => format!("{name} no longer updates automatically."),
            PackageAction::Remove => format!("{name} is removed."),
        })
    }
}

#[derive(Clone)]
enum Picture {
    Loading,
    Ready(egui::TextureHandle),
    Failed,
}

/// The plugin manager: a searchable list beside the selected plugin's details.
pub(crate) struct PluginList {
    manager: PackageManager,
    runtime: tokio::runtime::Handle,
    state: Arc<Mutex<PluginListState>>,
    /// Icons by plugin and loaded version, and screenshots by address.
    pictures: Arc<DashMap<String, Picture>>,
    tab: Tab,
    search: String,
    selected: String,
    focus: Focus,
    reveal: bool,
    refreshed: bool,
}

impl PluginList {
    pub(crate) const ICON_SIZE: u32 = 256;
    const IMAGE_SIZE: u32 = 1024;
    const ICON_LIMIT: u32 = 4096;

    pub(crate) fn new(manager: PackageManager, runtime: tokio::runtime::Handle) -> Self {
        Self {
            manager,
            runtime,
            state: Arc::default(),
            pictures: Arc::default(),
            tab: Tab::All,
            search: String::new(),
            selected: String::new(),
            focus: Focus::List,
            reveal: false,
            refreshed: false,
        }
    }

    pub(crate) fn open_resources(&mut self, owner: String) {
        if !owner.is_empty() {
            self.tab = Tab::Resources(owner);
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.state.lock().working.is_some()
    }

    /// Whether the list has the focus, with nothing to step back from.
    pub(super) fn at_start(&self) -> bool {
        !matches!(self.tab, Tab::Resources(_))
            && matches!(self.focus, Focus::List | Focus::Tools(_))
    }

    /// Whether plugins were installed or removed since the last call.
    pub(super) fn take_changed(&self) -> bool {
        std::mem::take(&mut self.state.lock().changed)
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, actions: &[NavAction]) {
        for action in actions {
            let action = match action {
                NavAction::Up => PromptAction::Previous,
                NavAction::Down => PromptAction::Next,
                NavAction::Left => PromptAction::Left,
                NavAction::Right => PromptAction::Right,
                NavAction::Confirm => PromptAction::Activate,
                NavAction::Cancel => PromptAction::Cancel,
                NavAction::PrevTab | NavAction::NextTab => continue,
            };
            self.act(ui.ctx(), action);
        }
        self.draw(ui, &OverlayStyle::default(), &mut None);
    }

    fn start(&self, ctx: &egui::Context, change: Change) {
        {
            let mut state = self.state.lock();
            state.working = Some(change.progress());
            state.message = None;
            state.pending = None;
        }
        let changed = !matches!(change, Change::Refresh);
        let outcome = change.outcome();
        let (manager, state, ctx) = (self.manager.clone(), self.state.clone(), ctx.clone());
        self.runtime.spawn(async move {
            let progress_state = state.clone();
            let repaint = ctx.clone();
            let manager = manager.with_progress(move |progress| {
                progress_state.lock().progress = progress;
                repaint.request_repaint();
            });
            let result = match change {
                Change::Refresh => manager.refresh().await.map(|()| None),
                Change::Tool(tool, owner) => tool.run(&manager, owner).await,
                Change::Apply(package, action) => manager.apply(&package.id, action).await,
                Change::Install(release) => manager.install(*release).await.map(|()| None),
            };
            let packages = manager.list().await;
            let mut state = state.lock();
            match result {
                Ok(None) => state.message = outcome,
                Ok(pending) => {
                    state.pending = pending;
                    state.asking = true;
                }
                Err(error) => state.message = Some(error.to_string()),
            }
            match packages {
                Ok(mut packages) => {
                    packages.sort_by(|a, b| a.category.cmp(&b.category));
                    state.packages = Arc::new(packages);
                }
                Err(error) => state.message = Some(error.to_string()),
            }
            state.changed |= changed;
            state.working = None;
            state.progress = None;
            drop(state);
            ctx.request_repaint();
        });
    }

    fn matching<'a>(&self, packages: &'a [PackageListing]) -> Vec<&'a PackageListing> {
        let search = self.search.to_lowercase();
        packages
            .iter()
            .filter(|package| self.tab.includes(package))
            .filter(|package| {
                if search.is_empty() {
                    return true;
                }
                let text = format!(
                    "{} {} {} {} {}",
                    package.name,
                    package.id,
                    package.category.as_ref().unwrap_or(&package.class),
                    package.description.as_deref().unwrap_or_default(),
                    package.authors.join(" "),
                )
                .to_lowercase();
                search.split_whitespace().all(|word| text.contains(word))
            })
            .collect()
    }

    fn buttons(&self, package: &PackageListing) -> Vec<Button> {
        let pending = self.state.lock();
        if pending
            .pending
            .as_ref()
            .is_some_and(|release| release.listing.id == package.id)
        {
            return vec![Button::Allow, Button::Deny];
        }
        let mut buttons = package
            .actions()
            .into_iter()
            .map(Button::Apply)
            .collect::<Vec<_>>();
        if package.has_resources {
            buttons.insert(0, Button::Resources);
        }
        buttons
    }

    fn selection(&self) -> Option<PackageListing> {
        let state = self.state.lock();
        if let Some(release) = &state.pending
            && release.listing.id == self.selected
        {
            return Some(release.listing.clone());
        }
        state
            .packages
            .iter()
            .find(|package| package.id == self.selected)
            .cloned()
    }

    fn open_tab(&mut self, tab: Tab, packages: &[PackageListing]) {
        if self.tab != tab
            && (matches!(tab, Tab::Resources(_)) || matches!(self.tab, Tab::Resources(_)))
        {
            self.search.clear();
        }
        self.tab = tab;
        self.select_listed(packages);
        self.reveal = true;
    }

    fn shift_tab(&mut self, right: bool) {
        let packages = self.state.lock().packages.clone();
        let tabs = Tab::available(&packages);
        let position = tabs
            .iter()
            .position(|(tab, _)| *tab == self.tab)
            .unwrap_or(0);
        let next = if right {
            (position + 1).min(tabs.len() - 1)
        } else {
            position.saturating_sub(1)
        };
        self.open_tab(tabs[next].0.clone(), &packages);
    }

    /// Moves the selection to the first listed plugin unless it is already on a listed one.
    fn select_listed(&mut self, packages: &[PackageListing]) {
        let matching = self.matching(packages);
        if !matching.iter().any(|package| package.id == self.selected) {
            self.selected = matching
                .first()
                .map_or_else(String::new, |package| package.id.clone());
            self.reveal = true;
        }
    }

    fn tools(&self, packages: &[PackageListing]) -> Vec<Tool> {
        let mut tools = Vec::new();
        match &self.tab {
            Tab::Resources(owner)
                if packages
                    .iter()
                    .any(|row| row.id == *owner && row.can_import) =>
            {
                tools.extend([Tool::Zip, Tool::Folder]);
            }
            Tab::All => tools.push(Tool::Plugin),
            _ => {}
        }
        if packages.iter().any(PackageListing::updates_unattended) {
            tools.push(Tool::UpdateAll);
        }
        tools
    }

    fn step(&mut self, down: bool) {
        let packages = self.state.lock().packages.clone();
        let count = self.tools(&packages).len();
        self.focus = match (self.focus, down) {
            (Focus::Tabs, false) | (Focus::Search, false) => Focus::Tabs,
            (Focus::Tabs, true) => Focus::Search,
            (Focus::Search, true) if count > 0 => Focus::Tools(0),
            (Focus::Tools(index), true) if index + 1 < count => Focus::Tools(index + 1),
            (Focus::Search, true) | (Focus::Tools(_), true) => Focus::List,
            (Focus::Tools(0), false) => Focus::Search,
            (Focus::Tools(index), false) => Focus::Tools(index - 1),
            (Focus::List, _) => {
                let matching = self.matching(&packages);
                let position = matching
                    .iter()
                    .position(|package| package.id == self.selected);
                let next = match (position, down) {
                    (Some(position), true) => Some((position + 1).min(matching.len() - 1)),
                    (Some(position), false) => position.checked_sub(1),
                    (None, _) => (!matching.is_empty()).then_some(0),
                };
                match next {
                    Some(next) => {
                        self.selected.clone_from(&matching[next].id);
                        self.reveal = true;
                        Focus::List
                    }
                    None if count > 0 => Focus::Tools(count - 1),
                    None => Focus::Search,
                }
            }
            (Focus::Buttons(index), _) => {
                let last = self
                    .selection()
                    .map_or(0, |package| self.buttons(&package).len().saturating_sub(1));
                let index = if down {
                    index + 1
                } else {
                    index.saturating_sub(1)
                };
                Focus::Buttons(index.min(last))
            }
        };
    }

    fn enter(&mut self) {
        if self
            .selection()
            .is_some_and(|package| !self.buttons(&package).is_empty())
        {
            self.focus = Focus::Buttons(0);
        }
    }

    fn activate(&mut self, ctx: &egui::Context) {
        match self.focus {
            Focus::Tabs | Focus::Search => self.focus = Focus::List,
            Focus::Tools(index) => {
                let packages = self.state.lock().packages.clone();
                if let Some(tool) = self.tools(&packages).get(index) {
                    self.run_tool(ctx, *tool);
                }
            }
            Focus::List => self.enter(),
            Focus::Buttons(index) => {
                if let Some(package) = self.selection()
                    && let Some(button) = self.buttons(&package).get(index)
                {
                    self.press(ctx, package, *button);
                }
            }
        }
    }

    fn run_tool(&mut self, ctx: &egui::Context, tool: Tool) {
        if !self.busy() {
            self.focus = Focus::List;
            let owner = match &self.tab {
                Tab::Resources(id) => Some(id.clone()),
                _ => None,
            };
            self.start(ctx, Change::Tool(tool, owner));
        }
    }

    fn press(&mut self, ctx: &egui::Context, package: PackageListing, button: Button) {
        if self.busy() {
            return;
        }
        self.focus = Focus::List;
        let pending = self.state.lock().pending.take();
        match (button, pending) {
            (Button::Resources, _) => {
                let packages = self.state.lock().packages.clone();
                self.open_tab(Tab::Resources(package.id), &packages);
            }
            (Button::Allow, Some(release)) => self.start(ctx, Change::Install(Box::new(release))),
            (Button::Apply(action), _) => self.start(ctx, Change::Apply(Box::new(package), action)),
            _ => {}
        }
    }

    /// Keeps the selection on a listed plugin, and brings up a release that needs permissions.
    fn settle(&mut self, packages: &[PackageListing], searched: bool) {
        let asking = {
            let mut state = self.state.lock();
            std::mem::take(&mut state.asking)
                .then(|| {
                    state
                        .pending
                        .as_ref()
                        .map(|release| release.listing.id.clone())
                })
                .flatten()
        };
        if let Some(id) = asking {
            self.selected = id;
            self.focus = Focus::Buttons(1);
            self.reveal = true;
            return;
        }
        if searched || self.selection().is_none() {
            self.select_listed(packages);
        }
    }

    fn draw_tab(
        &self,
        ui: &mut egui::Ui,
        style: &OverlayStyle,
        tab: &Tab,
        title: &str,
    ) -> egui::Response {
        let body = style.body.size;
        let active = *tab == self.tab;
        let focused = active && self.focus == Focus::Tabs;
        let color = match (focused, active) {
            (true, _) => style.selection_text,
            (false, true) => style.title.color,
            (false, false) => style.body.color,
        };
        let galley = egui::WidgetText::from(style.paragraph(title).color(color)).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        );
        let size = galley.size() + Vec2::new(body * 1.4, body);
        let (rect, response) = ui.allocate_exact_size(size, OverlayStyle::PRESS);
        let fill = match (focused, response.hovered()) {
            (true, _) => style.selection,
            (false, true) => style.choice.hover,
            _ => egui::Color32::TRANSPARENT,
        };
        let painter = ui.painter();
        painter.rect_filled(rect, style.choice.rounding, fill);
        painter.galley(rect.center() - galley.size() / 2.0, galley, color);
        if active {
            let line = egui::Stroke::new(2.0_f32, style.accent);
            painter.hline(rect.x_range(), rect.bottom(), line);
        }
        response
    }

    fn draw_tabs(&mut self, ui: &mut egui::Ui, style: &OverlayStyle) {
        let packages = self.state.lock().packages.clone();
        let body = style.body.size;
        let tabs = Tab::available(&packages);
        if !packages.is_empty() && !tabs.iter().any(|(tab, _)| *tab == self.tab) {
            self.open_tab(Tab::All, &packages);
        }
        let (classes, owners) =
            tabs.split_at(tabs.partition_point(|(tab, _)| !matches!(tab, Tab::Resources(_))));
        for strip in [classes, owners] {
            if strip.is_empty() {
                continue;
            }
            ui.horizontal_wrapped(|ui| {
                if matches!(strip[0].0, Tab::Resources(_)) {
                    egui::Frame::none()
                        .inner_margin(egui::Margin::symmetric(body * 0.7, body * 0.5))
                        .show(ui, |ui| {
                            ui.label(style.paragraph("Resources"));
                        });
                }
                for (tab, title) in strip {
                    let response = self.draw_tab(ui, style, tab, title);
                    if response.clicked() {
                        self.focus = Focus::List;
                        self.open_tab(tab.clone(), &packages);
                    }
                }
            });
        }
        ui.painter().hline(
            ui.max_rect().x_range(),
            ui.min_rect().bottom(),
            egui::Stroke::new(1.0_f32, style.divider),
        );
    }

    fn draw_list(
        &mut self,
        ui: &mut egui::Ui,
        style: &OverlayStyle,
        backdrop: &mut Option<OverlayBackdrop>,
    ) {
        let gap = style.body.size * 0.6;
        let packages = self.state.lock().packages.clone();
        let searched = self.draw_search(ui, style);
        self.settle(&packages, searched);
        ui.add_space(gap);
        for (index, tool) in self.tools(&packages).into_iter().enumerate() {
            let size = Vec2::new(ui.available_width(), style.button_height());
            let focused = self.focus == Focus::Tools(index);
            if style
                .draw_button(ui, &style.button, tool.label(), size, focused, backdrop)
                .clicked()
            {
                self.run_tool(ui.ctx(), tool);
            }
            ui.add_space(gap);
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            self.draw_status(ui, style);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                self.draw_rows(ui, style, &packages);
            });
        });
    }

    /// Draws the search field, and returns whether its text changed.
    fn draw_search(&mut self, ui: &mut egui::Ui, style: &OverlayStyle) -> bool {
        let hint = match self.tab {
            Tab::Resources(_) => "Search resources",
            _ => "Search plugins",
        };
        let response = style.draw_search(ui, &mut self.search, hint);
        if response.gained_focus() {
            self.focus = Focus::Search;
        } else if self.focus != Focus::Search {
            response.surrender_focus();
        } else if response.lost_focus() {
            self.focus = Focus::List;
        } else if !response.has_focus() {
            response.request_focus();
        }
        response.changed()
    }

    fn draw_status(&self, ui: &mut egui::Ui, style: &OverlayStyle) {
        let (busy, status, progress) = {
            let state = self.state.lock();
            let status = state.working.clone().or_else(|| state.message.clone());
            (state.working.is_some(), status, state.progress.clone())
        };
        let Some(status) = status else { return };
        let text = style.paragraph(&status).size(style.body.size - 1.0);
        ui.horizontal(|ui| {
            if busy {
                ui.add(
                    egui::Spinner::new()
                        .size(style.body.size)
                        .color(style.accent),
                );
                ui.add_space(style.body.size * 0.5);
            }
            ui.add(egui::Label::new(text).wrap());
        });
        if let Some(progress) = progress {
            let stage = progress.stage;
            let done = progress.completed as f64 / 1048576.0;
            if let Some(total) = progress.total.filter(|size| *size > 0) {
                let fraction = (progress.completed as f32 / total as f32).min(1.0);
                let label = format!("{stage}  {}%  ·  {done:.2} MiB", (fraction * 100.0) as u32);
                ui.add(
                    egui::ProgressBar::new(fraction)
                        .fill(style.accent)
                        .desired_height(style.body.size * 0.4)
                        .desired_width(ui.available_width()),
                );
                ui.add(
                    egui::Label::new(style.paragraph(&label).size(style.body.size - 1.0)).wrap(),
                );
            } else {
                ui.label(style.paragraph(&format!("{stage}  {done:.2} MiB")));
            }
        }
        ui.add_space(style.body.size * 0.6);
    }

    fn draw_rows(&mut self, ui: &mut egui::Ui, style: &OverlayStyle, packages: &[PackageListing]) {
        let matching = self.matching(packages);
        if matching.is_empty() && !packages.is_empty() {
            let message = match self.tab {
                Tab::Resources(_) if self.search.is_empty() => "No resources available.",
                Tab::Resources(_) => "No resources match your search.",
                _ => "No plugins match your search.",
            };
            ui.label(style.paragraph(message));
            return;
        }
        let reveal = std::mem::take(&mut self.reveal);
        ScrollArea::vertical()
            .id_salt(("plugin-rows", &self.tab))
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for group in matching.chunk_by(|a, b| a.category == b.category) {
                    let top = ui.cursor().top();
                    if let Some(category) = &group[0].category {
                        let body = style.body.size;
                        egui::Frame::none()
                            .inner_margin(egui::Margin::symmetric(body * 0.9, body * 0.4))
                            .show(ui, |ui| {
                                let label = format!("{category} ({})", group.len());
                                ui.label(style.heading(&label).size(body));
                            });
                    }
                    for (index, package) in group.iter().enumerate() {
                        let response = self.draw_package(ui, style, package);
                        if reveal && package.id == self.selected {
                            let mut rect = response.rect;
                            if index == 0 {
                                rect.min.y = top;
                            }
                            ui.scroll_to_rect(rect, None);
                        }
                    }
                }
            });
    }

    fn draw_package(
        &mut self,
        ui: &mut egui::Ui,
        style: &OverlayStyle,
        package: &PackageListing,
    ) -> egui::Response {
        let color = match (package.updatable(), package.new_permissions.is_empty()) {
            (true, true) => style.accent,
            (true, false) => style.caution(),
            (false, _) => style.body.color,
        };
        let response = style.draw_row(
            ui,
            &package.name,
            (&package.status(), color),
            package.id == self.selected,
            self.focus == Focus::List,
        );
        if response.clicked() {
            self.selected.clone_from(&package.id);
            self.focus = Focus::List;
        }
        response
    }

    fn draw_details(
        &mut self,
        ui: &mut egui::Ui,
        style: &OverlayStyle,
        backdrop: &mut Option<OverlayBackdrop>,
    ) {
        let Some(package) = self.selection() else {
            return;
        };
        let body = style.body.size;
        self.draw_heading(ui, style, &package);
        ui.add_space(body);
        let buttons = self.buttons(&package);
        let gap = body * 0.6;
        let height = buttons.len() as f32 * (style.button_height() + gap);
        let text = (ui.available_height() - height).max(0.0);
        ui.allocate_ui(Vec2::new(ui.available_width(), text), |ui| {
            ui.set_min_height(text);
            self.draw_text(ui, style, &package);
        });
        let size = Vec2::new(ui.available_width(), style.button_height());
        for (index, button) in buttons.into_iter().enumerate() {
            ui.add_space(gap);
            let look = if button.primary() {
                &style.primary
            } else {
                &style.button
            };
            let focused = self.focus == Focus::Buttons(index);
            if style
                .draw_button(ui, look, button.label(), size, focused, backdrop)
                .clicked()
            {
                self.press(ui.ctx(), package.clone(), button);
            }
        }
    }

    fn draw_heading(&self, ui: &mut egui::Ui, style: &OverlayStyle, package: &PackageListing) {
        let body = style.body.size;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(body * 5.0), Sense::hover());
            match self.icon(ui.ctx(), package) {
                Some(Picture::Ready(icon)) => {
                    egui::Image::new(&icon)
                        .rounding(rect.height() * 0.2)
                        .paint_at(ui, rect);
                }
                _ => style.draw_badge(ui.painter(), rect, &package.name, style.title.color),
            }
            ui.add_space(body);
            ui.vertical(|ui| {
                ui.add(egui::Label::new(style.heading(&package.name)).wrap());
                ui.add_space(body * 0.3);
                let source = match &package.repository {
                    Some(repository) => format!("{} \u{b7} {repository}", package.class),
                    None => package
                        .category
                        .clone()
                        .unwrap_or_else(|| package.class.clone()),
                };
                for line in [package.status(), source] {
                    let text: RichText = style.paragraph(&line).size(body - 1.0);
                    ui.add(egui::Label::new(text).wrap());
                }
            });
        });
    }

    fn draw_text(&self, ui: &mut egui::Ui, style: &OverlayStyle, package: &PackageListing) {
        let request = self
            .state
            .lock()
            .pending
            .as_ref()
            .filter(|release| release.listing.id == package.id)
            .map(PreparedRelease::permission_request);
        ScrollArea::vertical()
            .id_salt(&package.id)
            .auto_shrink(false)
            .show(ui, |ui| {
                if let Some(description) = &package.description {
                    ui.label(style.paragraph(description).color(style.title.color));
                }
                if !package.authors.is_empty() {
                    ui.add_space(style.body.size * 0.6);
                    ui.label(style.paragraph(&format!("By {}", package.authors.join(", "))));
                }
                if let Some(request) = request {
                    ui.add_space(style.body.size);
                    ui.label(style.paragraph(&request).color(style.caution()));
                }
                for image in &package.images {
                    self.draw_image(ui, style, image);
                }
            });
    }

    /// Draws a screenshot, which starts loading once it scrolls into view.
    fn draw_image(&self, ui: &mut egui::Ui, style: &OverlayStyle, address: &str) {
        let width = ui.available_width();
        let gap = style.body.size * 0.8;
        let picture = self.pictures.get(address).map(|picture| picture.clone());
        let ratio = match &picture {
            Some(Picture::Failed) => return,
            Some(Picture::Ready(texture)) => texture.size_vec2().y / texture.size_vec2().x,
            Some(Picture::Loading) | None => 9.0 / 16.0,
        };
        ui.add_space(gap);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, width * ratio), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        if let Some(Picture::Ready(texture)) = &picture {
            egui::Image::new(texture)
                .rounding(style.body.size * 0.4)
                .paint_at(ui, rect);
            return;
        }
        egui::Spinner::new().color(style.accent).paint_at(
            ui,
            rect.shrink((rect.height() - style.body.size * 2.0) / 2.0),
        );
        if picture.is_none() {
            let source = PackageIcon::Published(address.to_owned());
            self.load(ui.ctx(), address.to_owned(), source, Self::IMAGE_SIZE);
        }
    }

    /// The plugin's icon, which starts loading the first time it is asked for.
    fn icon(&self, ctx: &egui::Context, package: &PackageListing) -> Option<Picture> {
        let source = package.icon.as_ref()?;
        let key = match &package.loaded {
            Some(version) => format!("{} {version}", package.id),
            None => package.id.clone(),
        };
        if let Some(icon) = self.pictures.get(&key) {
            return Some(icon.clone());
        }
        self.load(ctx, key, source.clone(), Self::ICON_SIZE);
        None
    }

    fn load(&self, ctx: &egui::Context, key: String, source: PackageIcon, size: u32) {
        self.pictures.insert(key.clone(), Picture::Loading);
        let (manager, pictures) = (self.manager.clone(), self.pictures.clone());
        let ctx = ctx.clone();
        self.runtime.spawn(async move {
            let decoded = match manager.icon(source).await {
                Ok(bytes) => tokio::task::spawn_blocking(move || Self::decode(&bytes, size))
                    .await
                    .map_err(|error| error.to_string())
                    .and_then(|decoded| decoded.map_err(|error| error.to_string())),
                Err(error) => Err(error.to_string()),
            };
            let picture = match decoded {
                Ok(image) => {
                    Picture::Ready(ctx.load_texture(&key, image, egui::TextureOptions::LINEAR))
                }
                Err(error) => {
                    tracing::warn!(key, error, "could not load a plugin image");
                    Picture::Failed
                }
            };
            pictures.insert(key, picture);
            ctx.request_repaint();
        });
    }

    pub(crate) fn decode(bytes: &[u8], size: u32) -> image::ImageResult<egui::ColorImage> {
        let mut reader =
            image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(Self::ICON_LIMIT);
        limits.max_image_height = Some(Self::ICON_LIMIT);
        reader.limits(limits);
        let icon = reader.decode()?.thumbnail(size, size).into_rgba8();
        let size = [icon.width() as usize, icon.height() as usize];
        Ok(egui::ColorImage::from_rgba_unmultiplied(size, &icon))
    }
}

impl OverlayPanel for PluginList {
    fn act(&mut self, ctx: &egui::Context, action: PromptAction) -> bool {
        match (self.focus, action) {
            (Focus::Tabs, PromptAction::Left | PromptAction::Right) => {
                self.shift_tab(action == PromptAction::Right);
            }
            (Focus::Tabs | Focus::Search, PromptAction::Cancel | PromptAction::Toggle) => {
                self.focus = Focus::List;
            }
            (Focus::Buttons(_), PromptAction::Cancel) => {
                self.focus = Focus::List;
                self.state.lock().pending = None;
            }
            (Focus::Buttons(_), PromptAction::Left | PromptAction::Toggle) => {
                self.focus = Focus::List;
            }
            (_, PromptAction::Cancel) => {
                let Tab::Resources(owner) = &self.tab else {
                    return true;
                };
                self.selected.clone_from(owner);
                let packages = self.state.lock().packages.clone();
                self.open_tab(Tab::All, &packages);
                self.focus = Focus::List;
            }
            (_, PromptAction::Previous) => self.step(false),
            (_, PromptAction::Next) => self.step(true),
            (_, PromptAction::Activate) => self.activate(ctx),
            (Focus::List | Focus::Tools(_), PromptAction::Right | PromptAction::Toggle) => {
                self.enter();
            }
            _ => {}
        }
        false
    }

    fn typing(&self) -> bool {
        self.focus == Focus::Search
    }

    fn draw(
        &mut self,
        ui: &mut egui::Ui,
        style: &OverlayStyle,
        backdrop: &mut Option<OverlayBackdrop>,
    ) {
        if !std::mem::replace(&mut self.refreshed, true) {
            self.start(ui.ctx(), Change::Refresh);
        }
        let panel = ui.available_rect_before_wrap();
        ui.allocate_rect(panel, Sense::hover());
        let gap = style.body.size * 1.5;
        let column = |rect| {
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min))
        };
        let mut tabs = ui.new_child(column(panel).id_salt("tabs"));
        tabs.spacing_mut().item_spacing = Vec2::ZERO;
        self.draw_tabs(&mut tabs, style);
        let top = tabs.min_rect().bottom() + style.body.size;
        let area = panel.with_min_y(top.min(panel.bottom()));
        let (mut left, mut right) = area.split_left_right_at_fraction(0.4);
        left.max.x -= gap / 2.0;
        right.min.x += gap / 2.0;
        ui.painter().vline(
            area.left() + area.width() * 0.4,
            area.y_range(),
            egui::Stroke::new(1.0_f32, style.divider),
        );
        let mut list = ui.new_child(column(left).id_salt("list"));
        list.spacing_mut().item_spacing = Vec2::ZERO;
        self.draw_list(&mut list, style, backdrop);
        let mut details = ui.new_child(column(right).id_salt("details"));
        details.spacing_mut().item_spacing = Vec2::ZERO;
        self.draw_details(&mut details, style, backdrop);
    }
}
