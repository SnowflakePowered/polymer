use super::{LibraryApi, LibraryBackend};
use crate::library::LibraryReader;
use actix::{AtomicResponse, Context, Handler, ResponseActFuture};
use polymer_deno::polymer::library::*;
use serde_json::{Value, json};

impl Handler<GamesList> for LibraryReader {
    type Result = ResponseActFuture<Self, Result<Value, LibraryError>>;

    fn handle(&mut self, GamesList { query }: GamesList, _: &mut Context<Self>) -> Self::Result {
        let catalog = self.catalog.clone();
        self.read(async move {
            catalog
                .query_games(query)
                .await
                .map(|page| {
                    json!({
                        "games": page.games.iter().map(Self::game_value).collect::<Vec<_>>(),
                        "total": page.total,
                    })
                })
                .map_err(|error| error.to_string())
        })
    }
}

impl Handler<GamesPlatforms> for LibraryReader {
    type Result = ResponseActFuture<Self, Result<Vec<String>, LibraryError>>;

    fn handle(&mut self, _: GamesPlatforms, _: &mut Context<Self>) -> Self::Result {
        let catalog = self.catalog.clone();
        self.read(async move {
            catalog
                .game_platforms()
                .await
                .map_err(|error| error.to_string())
        })
    }
}

impl Handler<GamesGet> for LibraryReader {
    type Result = ResponseActFuture<Self, Result<Value, LibraryError>>;

    fn handle(&mut self, GamesGet { id }: GamesGet, _: &mut Context<Self>) -> Self::Result {
        let catalog = self.catalog.clone();
        self.read(async move {
            catalog
                .game(Self::uuid(&id)?)
                .await
                .map(|game| game.as_ref().map_or(Value::Null, Self::game_value))
                .map_err(|error| error.to_string())
        })
    }
}

impl Handler<LaunchablesFind> for LibraryReader {
    type Result = ResponseActFuture<Self, Result<Value, LibraryError>>;

    fn handle(
        &mut self,
        LaunchablesFind { uri }: LaunchablesFind,
        _: &mut Context<Self>,
    ) -> Self::Result {
        let catalog = self.catalog.clone();
        self.read(async move {
            let uri = uri
                .parse::<polymer_library::LaunchableUri>()
                .map_err(|error| error.to_string())?;
            catalog
                .launchable_at(&uri)
                .await
                .map(|launchable| {
                    launchable
                        .as_ref()
                        .map_or(Value::Null, Self::launchable_value)
                })
                .map_err(|error| error.to_string())
        })
    }
}

impl Handler<LaunchablesGet> for LibraryReader {
    type Result = ResponseActFuture<Self, Result<Value, LibraryError>>;

    fn handle(
        &mut self,
        LaunchablesGet { id }: LaunchablesGet,
        _: &mut Context<Self>,
    ) -> Self::Result {
        let catalog = self.catalog.clone();
        self.read(async move {
            match catalog.launchable(Self::uuid(&id)?).await {
                Ok(launchable) => Ok(Self::launchable_value(&launchable)),
                Err(polymer_library::GameCatalogError::NotFound(_)) => Ok(Value::Null),
                Err(error) => Err(error.to_string()),
            }
        })
    }
}

impl Handler<Mods> for LibraryBackend {
    type Result = AtomicResponse<Self, Result<Value, LibraryError>>;
    fn handle(&mut self, Mods { command }: Mods, _: &mut Context<Self>) -> Self::Result {
        let catalog = self.catalog.clone();
        let plugins = self.scraping.plugins().clone();
        self.mutate(async move {
            if matches!(command, polymer_library::games::ModCommand::Formats) {
                let mut formats = catalog.mods(command).await.map_err(|e| e.to_string())?;
                for format in plugins.registry().mod_formats() {
                    let mut entry = json!(format);
                    entry["class"] = "emulator".into();
                    entry["label"] = format.id.into();
                    formats.as_array_mut().unwrap().push(entry);
                }
                return Ok(formats);
            }
            if let polymer_library::games::ModCommand::Codes { game } = &command {
                Self::refresh_codes(&catalog, &plugins, *game).await?;
            }
            catalog.mods(command).await.map_err(|e| e.to_string())
        })
    }
}

impl Handler<GamesDelete> for LibraryBackend {
    type Result = AtomicResponse<Self, Result<(), LibraryError>>;

    fn handle(&mut self, GamesDelete { id }: GamesDelete, _: &mut Context<Self>) -> Self::Result {
        let catalog = self.catalog.clone();
        self.mutate(async move {
            catalog
                .delete_game(Self::uuid(&id)?)
                .await
                .map_err(|error| error.to_string())
        })
    }
}

impl Handler<LaunchablesAdd> for LibraryBackend {
    type Result = AtomicResponse<Self, Result<Value, LibraryError>>;

    fn handle(
        &mut self,
        LaunchablesAdd {
            path,
            platform,
            parent_binary_id,
            artifact,
        }: LaunchablesAdd,
        _: &mut Context<Self>,
    ) -> Self::Result {
        let scraping = self.scraping.clone();
        let catalog = self.catalog.clone();
        let key_root = self.key_root.clone();
        self.mutate(async move {
            let parent = parent_binary_id.as_deref().map(Self::uuid).transpose()?;
            let installed = artifact
                .map(|artifact| {
                    let platform = platform
                        .clone()
                        .ok_or("an installed artifact requires its platform")?;
                    Ok::<_, String>((
                        polymer_library::LaunchableUri::artifact(
                            platform,
                            Self::uuid(&artifact.storage)?,
                            artifact.id,
                        ),
                        artifact.entrypoint,
                        artifact.package,
                    ))
                })
                .transpose()?;
            let source = std::path::PathBuf::from(path);
            let path = match &installed {
                Some((uri, ..)) => uri.package_path().map_err(|e| e.to_string())?,
                None => source.clone(),
            };
            let mut identified =
                crate::library::LibraryPackages::identify(&path, platform, parent, &key_root)
                    .await?
                    .map_err(|e| e.to_string())?;
            if identified.games.is_empty() {
                return Err("Use library import to add updates and DLC".into());
            }
            let mut packages = std::mem::take(&mut identified.games);
            let depot = match (installed, packages.as_mut_slice()) {
                (None, _) => None,
                (Some((uri, entrypoint, package_root)), [package]) => {
                    package.install(uri, entrypoint, package_root, &source);
                    Some(
                        polymer_library::LaunchableUri::file(&source)
                            .map_err(|error| error.to_string())?,
                    )
                }
                (Some(_), _) => {
                    return Err("an installed artifact must identify as one package".to_owned());
                }
            };
            let imports =
                Self::import_games(&scraping, packages, polymer_library::ImportOrigin::Manual)
                    .await?;
            identified
                .record(&catalog, polymer_library::ImportOrigin::Manual)
                .await
                .map_err(|e| e.to_string())?;
            if let Some(depot) = depot
                && let Some(launchable) = catalog
                    .launchable_at(&depot)
                    .await
                    .map_err(|error| error.to_string())?
            {
                catalog
                    .remove_launchable(launchable.id)
                    .await
                    .map_err(|error| error.to_string())?;
            }
            // Preserve the single-import response while exposing every collection entry.
            let mut response = imports.first().cloned().ok_or("no packages found")?;
            response["imports"] = json!(imports);
            Ok(response)
        })
    }
}

impl Handler<LaunchablesDelete> for LibraryBackend {
    type Result = AtomicResponse<Self, Result<(), LibraryError>>;

    fn handle(
        &mut self,
        LaunchablesDelete { id }: LaunchablesDelete,
        _: &mut Context<Self>,
    ) -> Self::Result {
        let catalog = self.catalog.clone();
        self.mutate(async move {
            catalog
                .remove_launchable(Self::uuid(&id)?)
                .await
                .map_err(|error| error.to_string())
        })
    }
}

impl LibraryBackend {
    async fn refresh_codes(
        catalog: &polymer_library::GameCatalog,
        plugins: &polymer_pluginhost::runtime::PluginRuntimeHandle,
        id: uuid::Uuid,
    ) -> Result<(), String> {
        let game = catalog
            .game(id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or("missing game")?;
        let Some(base) = game.launchables.iter().find(|l| l.binary_id == id) else {
            return Ok(());
        };
        let views = catalog
            .content_views(id, true)
            .await
            .map_err(|e| e.to_string())?;
        for format in plugins.registry().mod_formats().into_iter().filter(|f| {
            f.stack == polymer_consolestorage::installable::ModStack::Codes
                && f.platforms.contains(&game.platform)
        }) {
            let mut options = polymer_pluginhost::runtime::InvokeOptions::default();
            let mut sources = vec![];
            for (index, view) in views.iter().filter(|v| v.format == format.id).enumerate() {
                let resource = format!("content:{index}");
                let polymer_library::games::PackRoot::Directory(root) = &view.root else {
                    return Err("code sources must be sealed packs".into());
                };
                sources.push(json!({"modId":view.source,"resource":resource}));
                options.storage.directories.insert(
                    resource,
                    std::sync::Arc::new(polymer_vfs::ManifestVolume::new(root.clone())),
                );
            }
            let args = json!({"game":Self::launchable_value(base),"plugin":format.provider,"sources":sources,"format":format.id});
            let response = plugins
                .invoke_with_options(&format.provider, &["listCodes".into()], vec![args], options)
                .await;
            let Ok(response) = response else { continue };
            let Some(listings) = response.value.as_object() else {
                continue;
            };
            for (source, entries) in listings {
                if let Some(entries) = entries.as_array() {
                    catalog
                        .record_codes(id, &format.id, source, entries)
                        .await
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        Ok(())
    }

    pub(super) async fn import_games(
        scraping: &polymer_scraping::ScrapingEngine,
        packages: Vec<polymer_scraping::Package>,
        origin: polymer_library::ImportOrigin,
    ) -> Result<Vec<Value>, String> {
        let imported = polymer_scraping::Ingestor::import(scraping, packages, origin)
            .await
            .map_err(|error| error.to_string())?;
        Ok(imported
            .iter()
            .map(|(launchable, job)| {
                json!({
                    "launchable": Self::launchable_value(launchable), "job": job,
                })
            })
            .collect())
    }
}
