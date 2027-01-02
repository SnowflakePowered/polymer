use std::{collections::BTreeSet, sync::Arc};

use crate::content::LaunchAddons;
use consolespec::MachineSpec;
use parking_lot::Mutex;
use polymer_consolestorage::nand::VirtualNand;
use polymer_consolestorage::savegame::Package;
use polymer_consolestorage::{
    BatteryIdentity, BatterySaveRepo, CheckpointGate, CheckpointRequest, MountableStorage, SaveRepo,
};
use polymer_deno::polymer::{PolymerNotification, PolymerNotificationSender};
use polymer_library::keys::{KeyStore, PlatformKeys};
use polymer_library::{
    ConsoleStorage, InstalledArtifact, LaunchableUri, StorageKind, StorageManager,
};
use polymer_pluginhost::controller::{
    ControllerClient, SaveCheckpoint, SaveCheckpointRequest, SaveCheckpointSave,
};
use polymer_pluginhost::filesystem::StorageFactories;
use polymer_pluginhost::runtime::ExportInvocation;
use polymer_vfs::{
    BatteryStorageFactory, FinalizationReason, MaterializationScope, MemoryCardStorageFactory,
    NandVolumeFactory, ResourceFactory, ResourceFinalizer, VfsError, VfsResult, Volume,
};
use serde_json::Value;
use uuid::Uuid;

const SAVE_CHECKPOINT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(1);

/// The plugin session asked before mid-session save checkpoints. It is attached once the
/// emulator's controller session exists; until then, checkpoints proceed without asking.
#[derive(Clone, Default)]
pub struct CheckpointSession(Arc<Mutex<Option<ControllerClient>>>);

impl CheckpointSession {
    pub fn attach(&self, client: ControllerClient) {
        *self.0.lock() = Some(client);
    }

    fn gate(&self, storage: String) -> CheckpointGate {
        let session = self.clone();
        Box::new(move |request: CheckpointRequest| {
            let Some(client) = session.0.lock().clone() else {
                return Box::pin(async { true });
            };
            let message = SaveCheckpoint {
                request: SaveCheckpointRequest {
                    storage: storage.clone(),
                    save: SaveCheckpointSave {
                        id: format!("{:016x}", request.save.0),
                        path: request.root,
                    },
                    changed: request.changed,
                },
                timeout: SAVE_CHECKPOINT_TIMEOUT,
            };
            Box::pin(async move {
                match client.send(message).await {
                    Ok(Ok(ready)) => ready,
                    Ok(Err(error)) => {
                        tracing::warn!(%error, "onSaveCheckpoint failed; checkpointing anyway");
                        true
                    }
                    Err(_) => true,
                }
            })
        })
    }
}

struct SaveWatchFactory {
    inner: Arc<dyn ResourceFactory<dyn Volume>>,
    saves: Arc<dyn SaveRepo>,
    notification: GameSavedNotification,
    storage: String,
    checkpoints: CheckpointSession,
}

#[derive(Clone)]
struct GameSavedNotification {
    sender: PolymerNotificationSender,
    kind: StorageKind,
    platform: String,
    id: Uuid,
}

impl GameSavedNotification {
    fn publish(&self) {
        let notification = PolymerNotification::GameSaved {
            kind: self.kind.as_str().to_owned(),
            platform: self.platform.clone(),
            id: self.id.simple().to_string(),
        };
        if self.sender.send(notification).is_err() {
            tracing::debug!("gamesaved notification receiver is unavailable");
        }
    }
}

impl ResourceFactory<dyn Volume> for SaveWatchFactory {
    fn mounts_per_format(&self) -> bool {
        self.inner.mounts_per_format()
    }

    fn materialize_in(&self, scope: &mut MaterializationScope) -> VfsResult<Arc<dyn Volume>> {
        let watcher = self.saves.watch_saves(&[])?;
        let baseline_runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()?;
        let backend = scope.build(&*self.inner)?;
        let baseline_saves = self.saves.clone();
        let baseline = std::thread::Builder::new()
            .name("polymer-save-baseline".to_owned())
            .spawn(move || baseline_runtime.block_on(baseline_saves.checkpoint_saves()))?;
        baseline
            .join()
            .map_err(|_| VfsError::Unsupported("save history baseline panicked".to_owned()))??;
        let saves = self.saves.clone();
        let notification = self.notification.clone();
        let gate = self.checkpoints.gate(self.storage.clone());
        let (stop, mut stopped) = tokio::sync::mpsc::unbounded_channel::<
            std::sync::mpsc::SyncSender<Result<(), polymer_consolestorage::Error>>,
        >();
        let thread = std::thread::Builder::new()
            .name("polymer-save-history".to_owned())
            .spawn(move || {
                runtime.block_on(async move {
                    loop {
                        tokio::select! {
                            request = stopped.recv() => {
                                let result = saves.checkpoint_saves().await;
                                if matches!(result, Ok(true)) {
                                    notification.publish();
                                }
                                let finished = result.is_ok();
                                if let Some(reply) = request {
                                    let _ = reply.send(result.map(|_| ()));
                                } else {
                                    result?;
                                    return Ok(());
                                }
                                if finished {
                                    return Ok(());
                                }
                            },
                            _ = watcher.changed() => {
                                if checkpoint_saves_logged(&*saves, &gate).await {
                                    notification.publish();
                                }
                            },
                        }
                    }
                })
            })?;
        scope.push(Arc::new(SaveWatchingLease {
            task: Mutex::new(SaveWatchingTask {
                stop,
                thread: Some(thread),
            }),
        }));
        Ok(backend)
    }
}

struct SaveWatchingLease {
    task: Mutex<SaveWatchingTask>,
}

struct SaveWatchingTask {
    stop: tokio::sync::mpsc::UnboundedSender<
        std::sync::mpsc::SyncSender<Result<(), polymer_consolestorage::Error>>,
    >,
    thread: Option<std::thread::JoinHandle<Result<(), polymer_consolestorage::Error>>>,
}

impl SaveWatchingLease {
    fn stop(&self) -> VfsResult<()> {
        let mut task = self.task.lock();
        if task.thread.is_none() {
            return Ok(());
        }
        let (finished, result) = std::sync::mpsc::sync_channel(1);
        task.stop
            .send(finished)
            .map_err(|_| VfsError::Unsupported("save history watcher stopped".to_owned()))?;
        result
            .recv()
            .map_err(|_| VfsError::Unsupported("save history watcher stopped".to_owned()))?
            .map_err(VfsError::from)?;
        task.thread
            .take()
            .expect("the stop caller owns the history thread")
            .join()
            .map_err(|_| VfsError::Unsupported("save history watcher panicked".to_owned()))?
            .map_err(VfsError::from)
    }
}

impl ResourceFinalizer for SaveWatchingLease {
    fn finalize(&self, _reason: FinalizationReason) -> VfsResult<()> {
        self.stop()
    }
}

impl Drop for SaveWatchingLease {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

async fn checkpoint_saves_logged(saves: &dyn SaveRepo, gate: &CheckpointGate) -> bool {
    match saves.checkpoint_saves_gated(Some(gate)).await {
        Ok(changed) => changed,
        Err(error) => {
            tracing::error!(%error, "failed to checkpoint console save history");
            false
        }
    }
}

async fn select_artifact(
    manager: &StorageManager,
    console: &str,
    requested: &mut serde_json::Map<String, Value>,
    uri: Option<&LaunchableUri>,
) -> Result<(), String> {
    let Some(LaunchableUri::Artifact(InstalledArtifact {
        platform, storage, ..
    })) = uri
    else {
        return Ok(());
    };
    let Some((device, StorageKind::Nand)) = ConsoleStorage::default_device(platform) else {
        return Err(format!("{platform} has no NAND for installed titles"));
    };
    let saves = match requested
        .get(device)
        .and_then(Value::as_array)
        .and_then(|selection| selection.first())
    {
        Some(saves) => saves.clone(),
        None => manager
            .default_selection(StorageKind::Nand, console)
            .await
            .map_err(|error| error.to_string())?[0]
            .clone(),
    };
    requested.insert(
        device.to_owned(),
        serde_json::json!([saves, storage.to_string()]),
    );
    Ok(())
}

struct LaunchStorageBuilder<'a> {
    owner: Option<String>,
    manager: Arc<StorageManager>,
    console: &'a str,
    declared: BTreeSet<&'static str>,
    metadata: Option<polymer_scraping::Package>,
    keys: Arc<PlatformKeys>,
    package: Option<Package>,
    launch_addons: LaunchAddons<'a>,
    notifications: PolymerNotificationSender,
    checkpoints: &'a CheckpointSession,
    storage: StorageFactories,
    content: crate::content::LaunchContent,
}

impl<'a> LaunchStorageBuilder<'a> {
    async fn new(
        manager: Option<Arc<StorageManager>>,
        catalog: Option<&'a polymer_library::GameCatalog>,
        console: &'a str,
        arguments: &Value,
        requested: &mut serde_json::Map<String, Value>,
        notifications: PolymerNotificationSender,
        checkpoints: &'a CheckpointSession,
    ) -> Result<Self, String> {
        let machine = MachineSpec::try_from(console).map_err(|error| error.to_string())?;
        let declared = machine
            .storage_devices()
            .map(|device| device.id())
            .collect();
        let manager = manager.ok_or_else(|| "console storage is unavailable".to_owned())?;
        let initial = arguments
            .get("initialDiscIndex")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0) as usize;
        let metadata = arguments
            .get("launchSet")
            .and_then(|set| set.get(initial))
            .and_then(|disc| disc.get("package"))
            .map(|value| serde_json::from_value::<polymer_scraping::Package>(value.clone()))
            .transpose()
            .map_err(|error| error.to_string())?;
        let default_device = ConsoleStorage::default_device(console);
        if let Some(key) = arguments.get("__variant").and_then(Value::as_str) {
            Self::keyed_selection(&manager, console, key, requested, default_device).await?;
        }
        select_artifact(
            &manager,
            console,
            requested,
            metadata.as_ref().map(|package| &package.uri),
        )
        .await?;
        if let Some((device, kind)) = default_device
            && !requested.contains_key(device)
        {
            let selection = manager
                .default_selection(kind, console)
                .await
                .map_err(|error| error.to_string())?;
            requested.insert(device.to_owned(), selection);
        }
        let key_store = KeyStore::open(manager.root().join("keys"))
            .await
            .map_err(|e| e.to_string())?;
        let keys = Arc::new(key_store.for_platform(console).map_err(|e| e.to_string())?);
        let package = metadata.as_ref().map(|package| {
            Package::new(package.serial.clone(), package.title_id.clone())
                .with_binary_digest(package.binary_digest.clone())
        });
        let launch_addons = LaunchAddons::new(
            catalog,
            console,
            arguments,
            metadata.as_ref(),
            &*keys,
            default_device,
        )
        .await?;
        Ok(Self {
            owner: arguments["__variant"].as_str().map(str::to_owned),
            manager,
            console,
            declared,
            metadata,
            keys,
            package,
            launch_addons,
            notifications,
            checkpoints,
            storage: StorageFactories::default(),
            content: Default::default(),
        })
    }

    async fn keyed_selection(
        manager: &StorageManager,
        console: &str,
        key: &str,
        requested: &mut serde_json::Map<String, Value>,
        default: Option<(&str, StorageKind)>,
    ) -> Result<(), String> {
        let named = requested.remove("batteryProfile");
        if BatterySaveRepo::supports(console) {
            let profile = named
                .as_ref()
                .or_else(|| requested.get("battery"))
                .and_then(Value::as_str);
            let id = manager
                .open_keyed(StorageKind::Battery, console, key, "battery", profile)
                .await
                .map_err(|e| e.to_string())?;
            requested.insert("battery".into(), id.to_string().into());
        }
        if let Some((device, _)) = default {
            requested.entry(device.to_owned()).or_insert(Value::Null);
        }
        for (device, selection) in requested.iter_mut().filter(|(name, _)| *name != "battery") {
            let kind = default
                .filter(|(name, _)| *name == device)
                .map(|(_, kind)| kind)
                .unwrap_or(StorageKind::MemoryCard);
            let selected = if selection.is_null() {
                polymer_library::StorageSelection::default()
            } else {
                polymer_library::StorageSelection::resolve(manager, console, selection)
                    .await
                    .map_err(|e| e.to_string())?
            };
            if selected.owner.is_some() {
                return Err("Use a shared profile name to select isolated variant saves".into());
            }
            if !selected.missing.is_empty() {
                return Err("Selected profile is unavailable".into());
            }
            let (save, nand) = if kind == StorageKind::Nand {
                let nand = match selected.nand {
                    Some(id) => id,
                    None => manager
                        .default_volume(kind, console)
                        .await
                        .map_err(|e| e.to_string())?,
                };
                (StorageKind::SaveRepo, Some(nand))
            } else {
                (kind, None)
            };
            let selected_profile = selected
                .saves
                .or(selected.memory_card)
                .map(|id| id.to_string());
            let profile = selected_profile.as_deref();
            let id = manager
                .open_keyed(save, console, key, device, profile)
                .await
                .map_err(|e| e.to_string())?;
            *selection = match nand {
                Some(nand) => serde_json::json!([id, nand]),
                None => id.to_string().into(),
            };
        }
        Ok(())
    }

    fn watch(
        &mut self,
        name: &str,
        factory: Arc<dyn ResourceFactory<dyn Volume>>,
        saves: Arc<dyn SaveRepo>,
        kind: StorageKind,
        id: Uuid,
    ) {
        let factory = Arc::new(SaveWatchFactory {
            inner: factory,
            saves,
            notification: GameSavedNotification {
                sender: self.notifications.clone(),
                kind,
                platform: self.console.to_owned(),
                id,
            },
            storage: name.to_owned(),
            checkpoints: self.checkpoints.clone(),
        });
        self.storage.devices.insert(name.to_owned(), factory);
    }

    async fn battery(
        &mut self,
        selection: Option<&Value>,
        profile: Option<&str>,
    ) -> Result<(), String> {
        let console = self.console;
        let (id, volume) = match selection {
            Some(selection) => {
                let id = selection
                    .as_str()
                    .ok_or_else(|| "storage device 'battery' requires string ids".to_owned())?;
                let id = Uuid::parse_str(id)
                    .map_err(|_| format!("`{id}` is not a console storage id for 'battery'"))?;
                let volume = self
                    .manager
                    .open(StorageKind::Battery, console, id)
                    .await
                    .map_err(|error| error.to_string())?;
                (id, volume)
            }
            None => {
                let package = self
                    .package
                    .as_ref()
                    .ok_or_else(|| format!("{console} battery saves require a launch package"))?;
                let title = self
                    .metadata
                    .as_ref()
                    .map(|package| package.filename.as_str())
                    .filter(|title| !title.is_empty())
                    .unwrap_or("Battery save");
                let identity = BatteryIdentity::from_package(console, title, package)
                    .map_err(|error| error.to_string())?;
                let identity = match profile {
                    Some(name) => identity.in_profile(name),
                    None => identity,
                };
                let id = identity.profile_id();
                let volume = self
                    .manager
                    .open_battery(console, id, Some(identity.title().to_owned()), profile)
                    .await
                    .map_err(|error| error.to_string())?;
                (id, volume)
            }
        };
        if volume.metadata().await.map_err(|e| e.to_string())?.owner != self.owner {
            return Err("Battery profile belongs to another game variant".into());
        }
        let battery = volume
            .downcast::<BatterySaveRepo>()
            .ok_or_else(|| format!("storage `{id}` is not a {console} battery save profile"))?;
        let saves: Arc<dyn SaveRepo> = battery.clone();
        self.watch(
            "battery",
            Arc::new(BatteryStorageFactory::new(battery, id)),
            saves,
            StorageKind::Battery,
            id,
        );
        Ok(())
    }

    async fn device(&mut self, name: &str, selection: &Value) -> Result<(), String> {
        if !self.declared.contains(name) {
            return Err(format!(
                "storage device '{name}' is not declared by console '{}'",
                self.console
            ));
        }
        let resolved =
            polymer_library::StorageSelection::resolve(&self.manager, self.console, selection)
                .await
                .map_err(|error| error.to_string())?;
        if resolved.owner != self.owner
            && (resolved.saves.is_some()
                || resolved.memory_card.is_some()
                || resolved.battery.is_some())
        {
            return Err("Save profile belongs to another game variant".into());
        }
        if !resolved.missing.is_empty() {
            return Err(format!(
                "storage device '{name}' references a missing volume"
            ));
        }
        if let (Some(save_id), Some(nand_id)) = (resolved.saves, resolved.nand) {
            return self.save_nand(name, save_id, nand_id).await;
        }
        let (kind, id) = [
            (StorageKind::Nand, resolved.nand),
            (StorageKind::SaveRepo, resolved.saves),
            (StorageKind::MemoryCard, resolved.memory_card),
            (StorageKind::Battery, resolved.battery),
        ]
        .into_iter()
        .find_map(|(kind, id)| id.map(|id| (kind, id)))
        .ok_or_else(|| format!("storage device '{name}' has no volume"))?;
        let volume = self
            .manager
            .open(kind, self.console, id)
            .await
            .map_err(|error| error.to_string())?;
        match volume {
            ConsoleStorage::Nand(nand) => {
                let root = self.compose(name, &nand, None).await?;
                self.storage.devices.insert(
                    name.to_owned(),
                    Arc::new(NandVolumeFactory::new(nand, root, None, vec![id])),
                );
                Ok(())
            }
            ConsoleStorage::MemoryCard(repo) => self.memory_card(name, repo, id).await,
            ConsoleStorage::SaveRepo(_) => Err(format!(
                "save repository `{id}` must be composed with a nand for '{name}'"
            )),
            ConsoleStorage::Battery(_) => Err(format!(
                "battery save profile `{id}` must use the reserved 'battery' key"
            )),
        }
    }

    async fn save_nand(&mut self, name: &str, save_id: Uuid, nand_id: Uuid) -> Result<(), String> {
        let save = self
            .manager
            .open(StorageKind::SaveRepo, self.console, save_id)
            .await
            .map_err(|error| error.to_string())?;
        let nand = self
            .manager
            .open(StorageKind::Nand, self.console, nand_id)
            .await
            .map_err(|error| error.to_string())?;
        let (ConsoleStorage::SaveRepo(save), ConsoleStorage::Nand(nand)) = (save, nand) else {
            return Err(format!("storage device '{name}' requires [save, nand]"));
        };
        let composed = self.compose(name, &nand, Some(&save)).await?;
        self.watch(
            name,
            Arc::new(NandVolumeFactory::new(
                nand,
                composed,
                Some(save.clone()),
                vec![save_id, nand_id],
            )),
            save,
            StorageKind::SaveRepo,
            save_id,
        );
        Ok(())
    }

    async fn compose(
        &mut self,
        name: &str,
        nand: &Arc<dyn VirtualNand>,
        save: Option<&Arc<dyn SaveRepo>>,
    ) -> Result<Arc<dyn MountableStorage>, String> {
        let (mounts, addons) = self.launch_addons.resolve(name, &**nand).await?;
        self.content.addons.extend(addons);
        if let Some(save) = save
            && let (Some(package), Some(path)) = (
                self.package.as_ref(),
                self.metadata
                    .as_ref()
                    .and_then(|metadata| metadata.uri.binary_path().ok()),
            )
            && let Err(error) = save.describe_launch(package, &path).await
        {
            tracing::warn!(%error, "could not describe saves from the launched game");
        }
        let composed = nand
            .compose_layers(
                save.cloned(),
                self.keys.clone(),
                mounts,
                self.content.layers.remove(name).unwrap_or_default(),
            )
            .await
            .map_err(|error| error.to_string())?;
        for pending in self.content.pending.remove(name).unwrap_or_default() {
            let task = pending.task;
            let overlay = (task.overlay)(
                &pending.root.path().join(task.source),
                &pending.title,
                &*composed,
            )?;
            let volume = polymer_vfs::ManifestVolume::patched(
                pending.root,
                task.source,
                task.target,
                overlay,
            )
            .map_err(|e| e.to_string())?;
            self.storage
                .directories
                .insert(pending.resource, Arc::new(volume));
        }
        Ok(composed)
    }

    async fn memory_card(
        &mut self,
        name: &str,
        repo: Arc<dyn polymer_consolestorage::MemoryCard>,
        id: Uuid,
    ) -> Result<(), String> {
        let layers = self.content.layers.remove(name).unwrap_or_default();
        let card = self
            .manager
            .prepare_card(id, repo.clone(), self.package.clone(), layers)
            .await
            .map_err(|e| e.to_string())?;
        if let Some((tree, capacity)) = card.directory() {
            if ConsoleStorage::device_for(self.console, StorageKind::MemoryCard) != Some(name) {
                return Err(format!("invalid memory card device '{name}'"));
            }
            for info in self
                .content
                .mods
                .iter_mut()
                .filter(|info| info["device"] == name)
            {
                if let Some(path) = info["entrypoint"].as_str() {
                    if !tree.path().join(path).is_file() {
                        return Err("missing pack entrypoint on selected card".into());
                    }
                    self.content.resume_disabled = true;
                }
                info["capacity"] = capacity.into();
                let resource = info["resource"].as_str().ok_or("missing layer resource")?;
                self.storage.directories.insert(
                    resource.into(),
                    Arc::new(polymer_vfs::ManifestVolume::new(tree.clone())),
                );
            }
        }
        self.watch(
            name,
            Arc::new(MemoryCardStorageFactory::new(card, id)),
            repo,
            StorageKind::MemoryCard,
            id,
        );
        Ok(())
    }

    fn finish(self) -> (StorageFactories, crate::content::LaunchContent) {
        (self.storage, self.content)
    }
}

pub async fn launch_storage(
    manager: Option<Arc<StorageManager>>,
    catalog: Option<Arc<polymer_library::GameCatalog>>,
    export_path: &[String],
    arguments: &[Value],
    notifications: PolymerNotificationSender,
    checkpoints: &CheckpointSession,
) -> Result<(StorageFactories, crate::content::LaunchContent), String> {
    if !ExportInvocation::is_emulator_launch(export_path) {
        return Ok(Default::default());
    }
    let Some(arguments) = arguments.first() else {
        return Ok(Default::default());
    };
    let requested = arguments
        .get("storage")
        .map(|storage| {
            storage
                .as_object()
                .ok_or_else(|| "launch storage must be an object".to_owned())
        })
        .transpose()?;
    let Some(console) = arguments.get("console").and_then(Value::as_str) else {
        if requested.is_none_or(serde_json::Map::is_empty) {
            return Ok(Default::default());
        }
        return Err("launch storage requires a string console".to_owned());
    };
    let mut content = crate::content::LaunchContent::default();
    let mut resources = StorageFactories::default();
    content
        .packs(
            catalog.as_deref(),
            arguments,
            &mut resources,
            arguments["retroAchievements"]["hardcore"] == true,
        )
        .await?;
    let battery_supported = BatterySaveRepo::supports(console);
    if requested.is_none_or(serde_json::Map::is_empty)
        && !battery_supported
        && ConsoleStorage::default_device(console).is_none()
    {
        return Ok((resources, content));
    }
    let mut requested = requested.cloned().unwrap_or_default();
    if let Some(device) = ConsoleStorage::device_for(console, StorageKind::MemoryCard)
        && content.layers.contains_key(device)
        && ConsoleStorage::supports(StorageKind::MemoryCard, console)
        && !requested.contains_key(device)
    {
        let selection = if arguments["__variant"].is_string() {
            Value::Null
        } else {
            manager
                .as_ref()
                .ok_or("console storage is unavailable")?
                .default_selection(StorageKind::MemoryCard, console)
                .await
                .map_err(|error| error.to_string())?
        };
        requested.insert(device.into(), selection);
    }
    let mut builder = LaunchStorageBuilder::new(
        manager,
        catalog.as_deref(),
        console,
        arguments,
        &mut requested,
        notifications,
        checkpoints,
    )
    .await?;
    content.selection = Some(Value::Object(requested.clone()));
    builder.content = content;
    builder.storage = resources;
    if battery_supported {
        let profile = requested.remove("batteryProfile");
        let name = match &profile {
            Some(Value::String(name))
                if !name.trim().is_empty()
                    && name.len() <= 128
                    && !name.eq_ignore_ascii_case("default")
                    && !requested.contains_key("battery") =>
            {
                Some(name.as_str())
            }
            Some(_) => return Err("Invalid or conflicting battery profile".into()),
            None => None,
        };
        builder.battery(requested.get("battery"), name).await?;
    }
    for (name, selection) in requested
        .iter()
        .filter(|(name, _)| !(battery_supported && *name == "battery"))
    {
        builder.device(name, selection).await?;
    }
    if !builder.content.pending.is_empty() || !builder.content.layers.is_empty() {
        return Err("missing required mod device".into());
    }
    Ok(builder.finish())
}
