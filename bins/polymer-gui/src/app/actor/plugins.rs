use super::{GuiActor, GuiState};
use actix::{Context, Handler, ResponseFuture};
use polymer_composition::overlay::{OverlayPrompt, PromptChoice};
use polymer_pluginhost::packages::{PackageAction, PackageListing, PackageManager};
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
            let Some(package) = self.choose(&packages, &selected, message).await? else {
                return Ok(());
            };
            selected.clone_from(&package.id);
            message = match self.choose_action(package).await? {
                Some(action) => self.apply(package, action).await?,
                None => Self::INTRODUCTION.to_owned(),
            };
        }
    }

    async fn choose<'a>(
        &self,
        packages: &'a [PackageListing],
        selected: &str,
        message: String,
    ) -> Result<Option<&'a PackageListing>, String> {
        let choices = packages
            .iter()
            .map(|package| PromptChoice {
                label: package.name.clone(),
                detail: format!("{} \u{b7} {}", package.class, package.status()),
                description: package.description.clone(),
            })
            .collect();
        let position = packages.iter().position(|package| package.id == selected);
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
        Ok(chosen.and_then(|index| packages.get(index)))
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
        let failure = self
            .during(
                format!("{} {}\u{2026}", action.progress(), package.name),
                self.packages.apply(&package.id, action),
            )
            .await?;
        Ok(failure.unwrap_or_else(|| match (action, &package.loaded) {
            (PackageAction::Install, None) => format!("{} is installed.", package.name),
            _ => format!("Restart Polymer to finish changing {}.", package.name),
        }))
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
