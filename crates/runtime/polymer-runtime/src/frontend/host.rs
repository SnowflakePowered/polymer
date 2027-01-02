use super::*;

impl PolymerHost for FrontendServices {
    fn observe_notification(&self, notification: &PolymerNotification) {
        use polymer_pluginhost::runtime::{ServiceEvent, ServiceEventName};
        if let PolymerNotification::InputChanged { index } = notification {
            self.deno_input.delivered(*index);
            return;
        }
        let PolymerNotification::EmulatorInstance(event) = notification else {
            return;
        };
        let (Some(launch), Some(name)) = (
            event["instanceId"]
                .as_u64()
                .and_then(|id| u32::try_from(id).ok()),
            event["eventName"]
                .as_str()
                .and_then(ServiceEventName::from_launch),
        ) else {
            return;
        };
        let launchable = if name.as_str() == "launch.closed" {
            self.launches
                .remove(&launch)
                .and_then(|(_, launchable)| launchable)
        } else {
            self.launches
                .get(&launch)
                .and_then(|launchable| launchable.clone())
        };
        let at = event["at"].as_u64().unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_millis() as u64)
        });
        self.record_play(
            launch,
            name.as_str(),
            launchable.as_deref(),
            at,
            &event["payload"],
        );
        self.plugins.handle().publish_service_event(ServiceEvent {
            name,
            launch,
            launchable,
            at,
            detail: event["payload"].clone(),
        });
    }

    fn scrape(&self, path: String) -> ApiFuture<Result<Value, String>> {
        Box::pin(async move {
            tokio::task::spawn_blocking(move || polymer_scraping::Package::from_path(path))
                .await
                .map_err(|error| format!("package detection task failed: {error}"))?
                .map_err(|error| error.to_string())
                .and_then(|package| {
                    serde_json::to_value(package).map_err(|error| error.to_string())
                })
        })
    }

    fn digest(
        &self,
        uri: String,
        binary: bool,
        algorithm: String,
    ) -> ApiFuture<Result<String, String>> {
        use polymer_pluginhost::digest::{DigestAlgorithm, Digestible, PackageBinary};
        Box::pin(async move {
            let algorithm: DigestAlgorithm = serde_json::from_value(Value::String(algorithm))
                .map_err(|error| error.to_string())?;
            let uri: polymer_library::LaunchableUri = uri
                .parse()
                .map_err(|error: polymer_library::GameCatalogError| error.to_string())?;
            tokio::task::spawn_blocking(move || {
                if binary {
                    PackageBinary(&uri.package_path()?).digest(algorithm)
                } else {
                    uri.binary_path()?.as_path().digest(algorithm)
                }
            })
            .await
            .map_err(|error| error.to_string())?
            .map_err(|error| error.to_string())
        })
    }

    fn describe_configuration(
        &self,
        launchable_id: String,
        preferred_emulator: Option<String>,
    ) -> ApiFuture<Result<Value, String>> {
        let service = self.launchable_configurations.clone();
        let defaults = self.configuration.clone();
        Box::pin(async move {
            service
                .ok_or("library configuration service is unavailable")?
                .describe(
                    &launchable_id,
                    defaults.ok_or("configuration service is unavailable")?,
                    preferred_emulator,
                )
                .await
        })
    }

    fn configure(
        &self,
        launchable_id: String,
        emulator: String,
        user_configuration: Option<Value>,
    ) -> ApiFuture<Result<Value, String>> {
        let service = self.launchable_configurations.clone();
        Box::pin(async move {
            service
                .ok_or("library configuration service is unavailable")?
                .configure(&launchable_id, &emulator, user_configuration)
                .await
        })
    }

    fn select_emulator(
        &self,
        launchable_id: String,
        emulator: Option<String>,
    ) -> ApiFuture<Result<(), String>> {
        let service = self.launchable_configurations.clone();
        Box::pin(async move {
            service
                .ok_or("library configuration service is unavailable")?
                .select(&launchable_id, emulator)
                .await
        })
    }

    fn platform_settings(&self) -> ApiFuture<Result<Value, String>> {
        let service = self.launchable_configurations.clone();
        Box::pin(async move {
            service
                .ok_or("library configuration service is unavailable")?
                .platforms()
                .await
        })
    }

    fn update_platform_settings(
        &self,
        platform: String,
        settings: polymer_deno::polymer::PlatformSettings,
    ) -> ApiFuture<Result<Value, String>> {
        let service = self.launchable_configurations.clone();
        Box::pin(async move {
            service
                .ok_or("library configuration service is unavailable")?
                .update_platform(&platform, settings)
                .await
        })
    }

    fn prepare_configuration(
        &self,
        launchable_id: String,
        mut request: Value,
    ) -> ApiFuture<Result<Value, String>> {
        let service = self.launchable_configurations.clone();
        let defaults = self.configuration.clone();
        let plugins = self.plugins.handle();
        let sources = self.input_sources.clone();
        let profiles = self.controller_api.controller_profiles();
        let assignments = self.controller_api.controller_assignments();
        Box::pin(async move {
            let service = service.ok_or("library configuration service is unavailable")?;
            let emulator = request["emulator"]
                .as_str()
                .ok_or("missing emulator")?
                .to_owned();
            let configuration = service.configure(&launchable_id, &emulator, None).await?;
            request["userConfiguration"] = configuration
                .get("values")
                .cloned()
                .unwrap_or_else(|| serde_json::json!({}));
            let ids = match request.get("launchSet") {
                Some(value) => serde_json::from_value::<Vec<String>>(value.clone())
                    .map_err(|error| error.to_string())?,
                None => vec![launchable_id.clone()],
            };
            if ids.first() != Some(&launchable_id) {
                return Err("configuration launchable must be the first launchSet entry".into());
            }
            let discs = service.launch_set(&ids).await?;
            let initial_index = request
                .get("initialDiscIndex")
                .map_or(Some(0), Value::as_u64)
                .filter(|index| *index < discs.len() as u64)
                .ok_or("initialDiscIndex is outside the launch set")?;
            let package = discs[0].1.clone();
            let addon_selection = request
                .as_object_mut()
                .and_then(|object| object.remove("addonSelection"));
            let mut prepared = crate::configuration::prepare_api_with_sources(
                plugins,
                defaults.ok_or("configuration service is unavailable")?,
                package,
                request,
                &sources,
                &profiles,
                &assignments,
                &launchable_id,
            )
            .await?;
            prepared["launchSet"] =
                Value::Array(discs.iter().map(|(record, _)| record.clone()).collect());
            prepared["arguments"]["launchSet"] = Value::Array(
                discs
                    .iter()
                    .map(|(record, package)| {
                        let mut entry = package.launch_entry();
                        entry["launchableId"] = record["id"].clone();
                        entry
                    })
                    .collect(),
            );
            prepared["arguments"]["initialDiscIndex"] = initial_index.into();
            if let Some(selection) = addon_selection {
                prepared["arguments"]["addonSelection"] = selection;
            }
            prepared["arguments"]["credentials"] = configuration
                .get("credentials")
                .cloned()
                .unwrap_or_else(|| serde_json::json!([]));
            Ok(prepared)
        })
    }

    fn controller_api_snapshot(&self) -> Value {
        self.controller_api.snapshot()
    }

    fn controller_api_command(&self, command: Value) -> ApiFuture<Result<Value, String>> {
        self.commands.controller_api(command)
    }

    fn input_get(&self, index: u8) -> Option<Value> {
        self.deno_input.get(index)
    }

    fn controller_device_command(&self, command: Value) -> Result<Value, String> {
        serde_json::from_value::<device_commands::ControllerDeviceCommand>(command)
            .map_err(|error| error.to_string())?
            .execute(&device_commands::DeviceCommandContext {
                hub: &self.input_sources,
                listener: &self.input_listener,
                captures: &self.calibration_captures,
            })
    }

    fn list_plugins(&self) -> Value {
        serde_json::to_value(self.plugins.handle().registry().descriptors())
            .expect("plugin descriptors are JSON-compatible")
    }

    fn credentials_list(&self) -> Value {
        serde_json::to_value(self.plugins.handle().credentials())
            .expect("credential summaries are JSON-compatible")
    }

    fn credentials_login(&self, id: String) -> ApiFuture<Result<(), String>> {
        let handle = self.plugins.handle();
        let Some((_, declaration)) = handle.registry().credential(&id) else {
            return Box::pin(async move { Err(format!("unknown credential '{id}'")) });
        };
        let window = self.commands.request(
            |recipients| &recipients.credentials.login,
            credentials::Login {
                page: credentials::LoginPage {
                    login: declaration.login.to_string(),
                    origins: declaration.origins.clone(),
                    fields: declaration.fields.clone(),
                    stylesheet: declaration.stylesheet().map(str::to_owned),
                },
            },
            "login windows are unavailable",
        );
        Box::pin(async move { Self::run_login(handle, id, window.await?).await })
    }

    fn pick_theme(&self, window: u8) -> ApiFuture<Result<Option<String>, String>> {
        self.commands.request(
            |recipients| &recipients.themes.pick,
            themes::PickTheme { window },
            "the theme picker is unavailable",
        )
    }

    fn plugin_packages(&self, refresh: bool, owner: String) -> ApiFuture<Result<Value, String>> {
        let packages = self.packages.clone();
        Box::pin(async move {
            let rows = if owner.is_empty() {
                if refresh {
                    packages
                        .refresh()
                        .await
                        .map_err(|error| error.to_string())?;
                }
                packages.list().await
            } else {
                packages.resources_for(&owner, refresh).await
            }
            .map_err(|error| error.to_string())?;
            serde_json::to_value(rows).map_err(|error| error.to_string())
        })
    }

    fn install_plugin(&self, plugin: String) -> ApiFuture<Result<(), String>> {
        let packages = self.packages.clone();
        Box::pin(async move {
            if plugin.starts_with("resource:") {
                return packages
                    .change_resource(&plugin, false)
                    .await
                    .map_err(|e| e.to_string());
            }
            let release = packages
                .prepare(&plugin)
                .await
                .map_err(|error| error.to_string())?;
            packages
                .install(release)
                .await
                .map_err(|error| error.to_string())
        })
    }

    fn import_package(
        &self,
        owner: String,
        source: String,
        bundled: bool,
        replace: bool,
        allow: Value,
    ) -> ApiFuture<Result<Value, String>> {
        let packages = self.packages.clone();
        Box::pin(async move {
            let row = if owner.is_empty() {
                let release = packages
                    .prepare_archive(source.into())
                    .await
                    .map_err(|e| e.to_string())?;
                if release.update && !replace {
                    return Err(format!("{} is already installed", release.listing.id));
                }
                if serde_json::to_value(&release.new_permissions).map_err(|e| e.to_string())?
                    != allow
                {
                    return Err(release.permission_request());
                }
                let id = release.listing.id.clone();
                packages.install(release).await.map_err(|e| e.to_string())?;
                packages
                    .list()
                    .await
                    .map_err(|e| e.to_string())?
                    .into_iter()
                    .find(|row| row.id == id)
                    .ok_or_else(|| format!("{id} did not load"))?
            } else {
                packages
                    .import_resource(&owner, source.into(), bundled, replace)
                    .await
                    .map_err(|e| e.to_string())?
            };
            serde_json::to_value(row).map_err(|e| e.to_string())
        })
    }

    fn plugin_permissions(
        &self,
        plugin: String,
        archive: bool,
    ) -> ApiFuture<Result<Value, String>> {
        let packages = self.packages.clone();
        Box::pin(async move {
            let release = if archive {
                packages.prepare_archive(plugin.into()).await
            } else if plugin.starts_with("resource:") {
                return Ok(serde_json::json!([]));
            } else {
                packages.prepare(&plugin).await
            }
            .map_err(|error| error.to_string())?;
            serde_json::to_value(release.new_permissions).map_err(|error| error.to_string())
        })
    }

    fn update_plugins(&self) -> ApiFuture<Result<Value, String>> {
        let packages = self.packages.clone();
        Box::pin(async move {
            let updated = packages.update().await.map_err(|error| error.to_string())?;
            serde_json::to_value(updated).map_err(|error| error.to_string())
        })
    }

    fn set_plugin_auto_update(
        &self,
        plugin: String,
        enabled: bool,
    ) -> ApiFuture<Result<(), String>> {
        let packages = self.packages.clone();
        Box::pin(async move {
            packages
                .set_auto_update(&plugin, enabled)
                .await
                .map_err(|error| error.to_string())
        })
    }

    fn remove_plugin(&self, plugin: String) -> ApiFuture<Result<(), String>> {
        let packages = self.packages.clone();
        Box::pin(async move {
            packages
                .remove(&plugin)
                .await
                .map_err(|error| error.to_string())
        })
    }

    fn manage_plugins(&self, window: u8, owner: String) -> ApiFuture<Result<(), String>> {
        self.commands.request(
            |recipients| &recipients.themes.manage,
            themes::ManagePlugins {
                window,
                owner,
                packages: self.packages.clone(),
            },
            "the plugin manager is unavailable",
        )
    }

    fn set_overlay_style(
        &self,
        style: polymer_deno::polymer::overlay::OverlayStyle,
    ) -> ApiFuture<Result<(), String>> {
        self.commands.request(
            |recipients| &recipients.themes.style,
            themes::SetOverlayStyle(style),
            "host prompts are unavailable",
        )
    }

    fn control_window(
        &self,
        control: polymer_deno::polymer::overlay::WindowControl,
    ) -> ApiFuture<Result<(), String>> {
        self.commands.request(
            |recipients| &recipients.themes.window,
            themes::ControlWindow(control),
            "the shell window is unavailable",
        )
    }

    fn credentials_logout(&self, id: String) -> ApiFuture<Result<(), String>> {
        let handle = self.plugins.handle();
        Box::pin(async move { handle.logout(&id).await.map_err(|error| error.message) })
    }

    fn credentials_user_info(&self, id: String) -> ApiFuture<Result<Value, String>> {
        let handle = self.plugins.handle();
        Box::pin(async move {
            handle
                .user_info(&id)
                .await
                .map(Option::unwrap_or_default)
                .map_err(|error| error.message)
        })
    }

    fn plugin_options(&self, plugin: String) -> ApiFuture<Result<Value, String>> {
        let handle = self.plugins.handle();
        Box::pin(async move {
            handle
                .options(&plugin)
                .await
                .map(Value::Object)
                .map_err(|error| error.message)
        })
    }

    fn set_plugin_option(
        &self,
        plugin: String,
        key: String,
        value: Value,
    ) -> ApiFuture<Result<(), String>> {
        let handle = self.plugins.handle();
        Box::pin(async move {
            handle
                .set_option(&plugin, &key, value)
                .await
                .map_err(|error| error.message)
        })
    }

    fn plugin_icon(&self, plugin: String) -> ApiFuture<Result<Option<String>, String>> {
        let handle = self.plugins.handle();
        Box::pin(async move { handle.icon(&plugin).await.map_err(|error| error.message) })
    }

    fn plugin_cache_size(&self, plugin: String, key: String) -> ApiFuture<Result<u64, String>> {
        let handle = self.plugins.handle();
        Box::pin(async move {
            handle
                .cache_size(&plugin, &key)
                .await
                .map_err(|error| error.message)
        })
    }

    fn clear_plugin_cache(&self, plugin: String, key: String) -> ApiFuture<Result<(), String>> {
        let handle = self.plugins.handle();
        Box::pin(async move {
            handle
                .clear_cache(&plugin, &key)
                .await
                .map_err(|error| error.message)
        })
    }

    fn invoke_plugin(
        &self,
        plugin: String,
        path: Vec<String>,
        mut arguments: Vec<Value>,
    ) -> ApiFuture<Value> {
        let handle = self.plugins.handle();
        let updates = self
            .library
            .as_ref()
            .map(|library| library.scraping.plugins().clone());
        let storage = self.storage.clone();
        let catalog = self.library.as_ref().map(LibraryService::catalog);
        let prepared = self.prepared.clone();
        let notifications = self.notifications.clone();
        Box::pin(async move {
            let launch = polymer_pluginhost::runtime::ExportInvocation::is_emulator_launch(&path);
            let permit = if launch {
                let permit = match emulator::LaunchPermit::acquire() {
                    Ok(permit) => permit,
                    Err(owner) => {
                        let error = PreparedLaunch::conflict(&owner, prepared.lock().as_ref());
                        return serde_json::json!({ "ok": false, "error": error });
                    }
                };
                if let Some(updates) = updates
                    && let Err(error) = updates.require_emulator_ready(&plugin).await
                {
                    return serde_json::json!({ "ok": false, "error": error });
                }
                arguments = match Self::prepare_launch_packages(arguments, catalog.as_deref()).await
                {
                    Ok(arguments) => arguments,
                    Err(error) => {
                        let error = polymer_pluginhost::runtime::PluginInvocationError::new(
                            "Error",
                            "PACKAGE_PREPARATION_FAILED",
                            error,
                        );
                        return serde_json::json!({ "ok": false, "error": error });
                    }
                };
                Some(permit)
            } else {
                None
            };
            let prepared_achievements = achievements::PreparedAchievements::prepare(
                &handle,
                &plugin,
                &path,
                &mut arguments,
            )
            .await;
            let hardcore = prepared_achievements
                .as_ref()
                .is_some_and(achievements::PreparedAchievements::hardcore);
            let checkpoints = crate::CheckpointSession::default();
            let (storage, mut content) = match crate::launch_storage(
                storage,
                catalog.clone(),
                &path,
                &arguments,
                notifications,
                &checkpoints,
            )
            .await
            {
                Ok(storage) => storage,
                Err(error) => {
                    let error = polymer_pluginhost::runtime::PluginInvocationError::new(
                        "Error",
                        "STORAGE_UNAVAILABLE",
                        error,
                    );
                    return serde_json::json!({ "ok": false, "error": error });
                }
            };
            let resume_disabled = content.resume_disabled;
            if launch && let Some(argument) = arguments.first_mut() {
                let mut supported = std::collections::BTreeSet::new();
                for entry in content.mods.iter().chain(&content.codes) {
                    if let Some(format) = entry["format"].as_str()
                        && !supported.contains(format)
                        && handle.registry().supports_mod(&plugin, format)
                    {
                        supported.insert(format.to_owned());
                    }
                }
                content.mods.retain(|m| {
                    m["required"] == true
                        || m["format"].as_str().is_some_and(|f| supported.contains(f))
                });
                content.codes.retain(|c| {
                    (!hardcore || c["hardcore"] == "allowed")
                        && c["format"].as_str().is_some_and(|f| supported.contains(f))
                });
                content.bind(argument);
            }
            let (quick_resume, quick_resume_cache) = if hardcore || resume_disabled {
                (None, None)
            } else {
                quickresume::QuickResume::prepare(&handle, &plugin, &path, &mut arguments).await
            };
            match handle
                .invoke_with_options(
                    &plugin,
                    &path,
                    arguments,
                    polymer_pluginhost::runtime::InvokeOptions {
                        storage,
                        quick_resume,
                        cancellation: None,
                    },
                )
                .await
            {
                Ok(mut result) => {
                    if let (Some(permit), Some(filesystem), Some(object)) = (
                        permit,
                        result.prepared_filesystem.take(),
                        result.value.as_object_mut(),
                    ) {
                        let request = PreparedLaunch {
                            token: uuid::Uuid::new_v4().to_string(),
                            filesystem,
                            controller: result.controller_session,
                            achievements: prepared_achievements,
                            permit,
                        };
                        request.register(object, &checkpoints, quick_resume_cache);
                        *prepared.lock() = Some(request);
                    }
                    serde_json::json!({ "ok": true, "value": result.value })
                }
                Err(error) => serde_json::json!({ "ok": false, "error": error }),
            }
        })
    }

    fn release_prepared_filesystem(&self, token: String) -> bool {
        let request = self
            .prepared
            .lock()
            .take_if(|request| request.token == token);
        if let Some(request) = request {
            request.discard();
            return true;
        }
        false
    }

    fn consolestorage(&self) -> Result<ConsoleStorage, String> {
        self.storage_service
            .as_ref()
            .map(crate::StorageService::client)
            .map_err(Clone::clone)
    }

    fn shaders(&self) -> Result<polymer_library::ShaderLibrary, String> {
        Ok(self.shaders.clone())
    }

    fn jobs(&self) -> Result<polymer_deno::polymer::Jobs, String> {
        self.job_service
            .as_ref()
            .map(crate::JobService::client)
            .map_err(Clone::clone)
    }

    fn library(&self) -> Result<Library, String> {
        self.library
            .as_ref()
            .map(LibraryService::client)
            .ok_or_else(|| "library service is unavailable".to_owned())
    }

    fn launch_conflict(&self) -> Value {
        emulator::LaunchPermit::current().map_or(Value::Null, |owner| {
            PreparedLaunch::conflict(&owner, self.prepared.lock().as_ref())
        })
    }

    fn emulator_close_active(&self, id: String, prepared: bool) -> ApiFuture<Result<bool, String>> {
        let Some(mut owner) = emulator::LaunchPermit::current() else {
            return Box::pin(async { Ok(true) });
        };
        if *owner.borrow() != id {
            return Box::pin(async { Ok(false) });
        }
        if prepared {
            let request = self
                .prepared
                .lock()
                .take_if(|request| request.permit.owns(&owner));
            return Box::pin(async move {
                if let Some(request) = request {
                    tokio::task::spawn_blocking(move || request.discard())
                        .await
                        .map_err(|error| error.to_string())?;
                }
                Ok(emulator::LaunchPermit::current().is_none())
            });
        }
        let close = self.commands.request(
            |recipients| &recipients.emulator.close_active,
            emulator::CloseActive {
                owner: owner.clone(),
            },
            "emulator host is unavailable",
        );
        Box::pin(async move {
            if !close.await? {
                return Ok(false);
            }
            let _ = owner.changed().await;
            Ok(emulator::LaunchPermit::current().is_none())
        })
    }

    fn emulator_launch(
        &self,
        token: InstanceToken,
        options: Value,
    ) -> ApiFuture<Result<(), String>> {
        let prepared = self.prepared.lock().take_if(|request| {
            options["preparedFilesystem"].as_str() == Some(request.token.as_str())
        });
        let Some(prepared) = prepared else {
            return Box::pin(async {
                Err("The launch request has expired or was already used.".into())
            });
        };
        self.launches
            .insert(token.0, options["launchable"].as_str().map(str::to_owned));
        if !options["quickResumeCache"].is_null() {
            self.record_play(
                token.0,
                "launch.resume",
                options["launchable"].as_str(),
                0,
                &Value::Null,
            );
        }
        let relay = prepared.achievements.map(|prepared| {
            let launchable = options["launchable"]
                .as_str()
                .and_then(|id| uuid::Uuid::parse_str(id).ok());
            prepared.forward(
                token,
                launchable,
                self.library.as_ref().map(LibraryService::catalog),
                self.notifications.clone(),
            )
        });
        self.commands.request(
            |recipients| &recipients.emulator.launch,
            emulator::Launch {
                token,
                options,
                prepared_filesystem: prepared.filesystem,
                controller_session: prepared.controller,
                permit: prepared.permit,
                relay,
            },
            "emulator host is unavailable",
        )
    }

    fn emulator_close(&self, token: InstanceToken, resumable: bool) {
        self.commands.notify(
            |recipients| &recipients.emulator.close,
            emulator::Close { token, resumable },
        );
    }

    fn emulator_set_volume(&self, token: InstanceToken, volume: f64) {
        self.commands.notify(
            |recipients| &recipients.emulator.set_volume,
            emulator::SetVolume { token, volume },
        );
    }

    fn emulator_set_muted(&self, token: InstanceToken, muted: bool) {
        self.commands.notify(
            |recipients| &recipients.emulator.set_muted,
            emulator::SetMuted { token, muted },
        );
    }

    fn emulator_message(&self, token: InstanceToken, name: String, args: Value) {
        self.commands.notify(
            |recipients| &recipients.emulator.message,
            emulator::Message { token, name, args },
        );
    }

    fn emulator_text_input(&self, token: InstanceToken, reply: Value) {
        self.commands.notify(
            |recipients| &recipients.emulator.text_input,
            emulator::TextInputReply { token, reply },
        );
    }

    fn emulator_input(&self, token: InstanceToken, active: bool) {
        self.commands.notify(
            |recipients| &recipients.emulator.input,
            emulator::Input { token, active },
        );
    }

    fn emulator_surface_resolution(
        &self,
        token: InstanceToken,
        index: u32,
    ) -> ApiFuture<Result<Option<[u32; 2]>, String>> {
        self.commands.request(
            |recipients| &recipients.emulator.surface_resolution,
            emulator::SurfaceResolution { token, index },
            "emulator host is unavailable",
        )
    }

    fn emulator_change_disc(
        &self,
        token: InstanceToken,
        index: u32,
    ) -> ApiFuture<Result<(), String>> {
        self.commands.request(
            |recipients| &recipients.emulator.change_disc,
            emulator::ChangeDisc { token, index },
            "emulator host is unavailable",
        )
    }

    fn emulator_pause_state(
        &self,
        token: InstanceToken,
        pause: bool,
        timeout: Duration,
    ) -> ApiFuture<Result<(), String>> {
        self.commands.request(
            |recipients| &recipients.emulator.pause_state,
            emulator::PauseState {
                token,
                pause,
                timeout,
            },
            "emulator host is unavailable",
        )
    }

    fn emulator_state_action(
        &self,
        token: InstanceToken,
        slot: u32,
        save: bool,
        timeout: Duration,
    ) -> ApiFuture<Result<(), String>> {
        self.commands.request(
            |recipients| &recipients.emulator.state_action,
            emulator::StateAction {
                token,
                slot,
                save,
                timeout,
            },
            "emulator host is unavailable",
        )
    }

    fn input_configure(&self, request_id: u32, transaction: Value) {
        self.commands.notify(
            |recipients| &recipients.input.configure,
            input::Configure {
                request_id,
                transaction,
            },
        );
    }
}
