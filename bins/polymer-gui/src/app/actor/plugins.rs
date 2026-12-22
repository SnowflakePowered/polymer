use super::{GuiActor, GuiState};
use actix::{Context, Handler, ResponseFuture};
use polymer_composition::overlay::{OverlayPrompt, PromptChoice};
use polymer_pluginhost::packages::{
    PackageAction, PackageListing, PackageManager, PackageManagerError, PreparedRelease,
};
use polymer_runtime::frontend::themes::ManagePlugins;

impl Handler<ManagePlugins> for GuiActor {
    type Result = ResponseFuture<Result<(), String>>;
    fn handle(&mut self, message: ManagePlugins, _: &mut Context<Self>) -> Self::Result {
        let prompts = PluginPrompts {
            state: self.state.clone(),
            window: message.window,
            packages: message.packages,
        };
        Box::pin(prompts.run())
    }
}

/// The plugin manager as a series of host prompts.
struct PluginPrompts {
    state: GuiState,
    window: u8,
    packages: PackageManager,
}

impl PluginPrompts {
    const INTRODUCTION: &str = "Choose a plugin to install, update or remove.";

    async fn run(self) -> Result<(), String> {
        let refreshed = self
            .during(
                "Looking for plugins\u{2026}".to_owned(),
                self.packages.refresh(),
            )
            .await?;
        let mut message = refreshed.unwrap_or_else(|| Self::INTRODUCTION.to_owned());
        let mut selected = String::new();
        loop {
            let packages = self
                .packages
                .list()
                .await
                .map_err(|error| error.to_string())?;
            let updates = packages.iter().any(PackageListing::updates_unattended);
            let Some(choice) = self.choose(&packages, updates, &selected, message).await? else {
                return Ok(());
            };
            let Some(package) = choice else {
                let failure = self
                    .during("Updating plugins\u{2026}".to_owned(), async {
                        self.packages.update().await.map(|_| ())
                    })
                    .await?;
                message = failure.unwrap_or_else(|| {
                    "Updates that ask for no new permissions are installed.".to_owned()
                });
                continue;
            };
            selected.clone_from(&package.id);
            message = match self.choose_action(package).await? {
                Some(action) => self.apply(package, action).await?,
                None => Self::INTRODUCTION.to_owned(),
            };
        }
    }

    /// Resolves with the chosen plugin, or with `Some(None)` to update all of them.
    async fn choose<'a>(
        &self,
        packages: &'a [PackageListing],
        updates: bool,
        selected: &str,
        message: String,
    ) -> Result<Option<Option<&'a PackageListing>>, String> {
        let update_all = updates.then(|| PromptChoice {
            label: "Update all".to_owned(),
            detail: "Updates that ask for new permissions are left out".to_owned(),
            description: None,
        });
        let choices = update_all
            .into_iter()
            .chain(packages.iter().map(|package| PromptChoice {
                label: package.name.clone(),
                detail: format!("{} \u{b7} {}", package.class, package.status()),
                description: package.description.clone(),
            }))
            .collect();
        let offset = usize::from(updates);
        let position = packages
            .iter()
            .position(|package| package.id == selected)
            .map(|position| position + offset);
        let chosen = self
            .ask(
                "Plugins",
                message,
                choices,
                position.unwrap_or(0),
                "Select",
                "Done",
            )
            .await?;
        Ok(chosen.map(|index| {
            index
                .checked_sub(offset)
                .and_then(|index| packages.get(index))
        }))
    }

    async fn choose_action(
        &self,
        package: &PackageListing,
    ) -> Result<Option<PackageAction>, String> {
        let actions = package.actions();
        let choices = actions
            .iter()
            .map(|action| PromptChoice {
                label: action.label().to_owned(),
                detail: match action {
                    PackageAction::Install | PackageAction::Update => package
                        .latest
                        .as_ref()
                        .map_or_else(String::new, |version| format!("v{version}")),
                    PackageAction::EnableAutoUpdate => {
                        "New versions install by themselves".to_owned()
                    }
                    PackageAction::DisableAutoUpdate => {
                        "New versions wait until you update".to_owned()
                    }
                    PackageAction::Remove => "Settings and saved data are kept".to_owned(),
                },
                description: None,
            })
            .collect();
        let source = package
            .repository
            .as_ref()
            .map_or_else(String::new, |repository| format!("\nFrom {repository}"));
        let message = format!(
            "{}\n{} \u{b7} {}{source}",
            package.description.as_deref().unwrap_or_default(),
            package.id,
            package.status(),
        );
        let chosen = self
            .ask(
                &package.name,
                message.trim().to_owned(),
                choices,
                0,
                "OK",
                "Back",
            )
            .await?;
        Ok(chosen.and_then(|index| actions.get(index).copied()))
    }

    async fn apply(
        &self,
        package: &PackageListing,
        action: PackageAction,
    ) -> Result<String, String> {
        let working = format!("{} {}\u{2026}", action.progress(), package.name);
        let mut release = None;
        let mut failure = self
            .during(working.clone(), async {
                release = self.packages.apply(&package.id, action).await?;
                Ok::<_, PackageManagerError>(())
            })
            .await?;
        if let Some(release) = release {
            if !self.allow(&release, action).await? {
                return Ok(Self::INTRODUCTION.to_owned());
            }
            failure = self.during(working, self.packages.install(release)).await?;
        }
        Ok(failure.unwrap_or_else(|| Self::outcome(package, action)))
    }

    async fn allow(
        &self,
        release: &PreparedRelease,
        action: PackageAction,
    ) -> Result<bool, String> {
        let allowed = self
            .ask(
                &format!("{} {}?", action.label(), release.listing.name),
                release.permission_request(),
                Vec::new(),
                0,
                action.label(),
                "Cancel",
            )
            .await?;
        Ok(allowed.is_some())
    }

    fn outcome(package: &PackageListing, action: PackageAction) -> String {
        let name = &package.name;
        match action {
            PackageAction::Install => format!("{name} is installed."),
            PackageAction::Update if package.class == "theme" => {
                format!("{name} is updated. A theme in use changes the next time it loads.")
            }
            PackageAction::Update => format!("{name} is updated."),
            PackageAction::EnableAutoUpdate => format!("{name} updates automatically."),
            PackageAction::DisableAutoUpdate => format!("{name} no longer updates automatically."),
            PackageAction::Remove => format!("{name} is removed."),
        }
    }

    /// Shows the loading card while `operation` runs, and returns why it failed, if it did.
    async fn during<E: std::fmt::Display>(
        &self,
        message: String,
        operation: impl Future<Output = Result<(), E>>,
    ) -> Result<Option<String>, String> {
        self.state.with(|state| state.set_loading(Some(message)))?;
        let failure = operation.await.err().map(|error| error.to_string());
        self.state.with(|state| state.set_loading(None))?;
        Ok(failure)
    }

    async fn ask(
        &self,
        title: &str,
        message: String,
        choices: Vec<PromptChoice>,
        selected: usize,
        confirm: &str,
        cancel: &str,
    ) -> Result<Option<usize>, String> {
        let (reply, chosen) = tokio::sync::oneshot::channel();
        self.state.with(|state| {
            state.show_prompt(
                self.window,
                OverlayPrompt {
                    title: title.to_owned(),
                    message,
                    choices,
                    selected,
                    confirm: confirm.to_owned(),
                    cancel: cancel.to_owned(),
                    reply: Box::new(move |chosen| {
                        let _ = reply.send(chosen);
                    }),
                },
            );
            Ok(())
        })?;
        Ok(chosen.await.ok().flatten())
    }
}
