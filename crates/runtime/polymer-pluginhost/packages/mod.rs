//! Installing, updating and removing the signed plugin archives Polymer loads.

mod listing;
mod release;
mod repositories;
mod resources;
mod updates;

pub use listing::{PackageAction, PackageIcon, PackageListing};
pub use polymer_pluginmanifest::PluginPermission;
pub use release::PreparedRelease;

use crate::{
    loading::{PluginRegistry, PluginRegistryError},
    plugin::PluginInstance,
};
use polymer_distribution::{Index, IndexEntry, PluginHeader, PluginListing, SignedArchive};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc, time::Duration};
use tokio::{
    sync::{Mutex, broadcast},
    time::Instant,
};

/// Manages the plugin archives in Polymer's package directory against the plugin index.
#[derive(Clone)]
pub struct PackageManager {
    progress: Option<ProgressCallback>,
    state: Arc<ManagerState>,
    runtime: Option<crate::runtime::PluginRuntimeHandle>,
}

type ProgressCallback = Arc<dyn Fn(Option<PackageProgress>) + Send + Sync>;

#[derive(Clone)]
pub struct PackageProgress {
    pub stage: &'static str,
    pub completed: u64,
    pub total: Option<u64>,
}

struct ManagerState {
    directories: polymer_library::Directories,
    resource_work: Mutex<()>,
    packages: PathBuf,
    index: PathBuf,
    registry: PluginRegistry,
    client: reqwest::Client,
    pinned: PathBuf,
    published: parking_lot::Mutex<Vec<(IndexEntry, PluginListing)>>,
    held: dashmap::DashMap<String, (semver::Version, Vec<PluginPermission>)>,
    checked: parking_lot::Mutex<Option<Instant>>,
    changes: broadcast::Sender<()>,
    work: Arc<Mutex<()>>,
}

#[derive(Debug, thiserror::Error)]
pub enum PackageManagerError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("invalid import: {0}")]
    Import(String),
    #[error("'{0}' is already installed")]
    Exists(String),
    #[error(transparent)]
    Archive(#[from] polymer_unarchive::Error),
    #[error("invalid resource index: {0}")]
    ResourceIndex(#[from] serde_json::Error),
    #[error(transparent)]
    Resource(#[from] crate::runtime::PluginInvocationError),
    #[error("could not reach the plugin repositories: {0}")]
    Http(#[from] reqwest::Error),
    #[error(transparent)]
    Distribution(#[from] polymer_distribution::Error),
    #[error(transparent)]
    Load(#[from] PluginRegistryError),
    #[error(transparent)]
    Package(#[from] polymer_pluginmanifest::PackageError),
    #[error(transparent)]
    Task(#[from] tokio::task::JoinError),
    #[error("no plugin repository publishes a compatible release of '{0}'")]
    Unavailable(String),
    #[error("plugin '{0}' is not installed")]
    NotInstalled(String),
    #[error("plugin '{0}' is loaded from a plugin folder that Polymer does not manage")]
    External(String),
}

impl PackageManager {
    const NETWORK_TIMEOUT: Duration = Duration::from_secs(30);

    pub fn new(directories: &polymer_library::Directories, registry: PluginRegistry) -> Self {
        Self {
            runtime: None,
            progress: None,
            state: Arc::new(ManagerState {
                directories: directories.clone(),
                resource_work: Mutex::new(()),
                packages: directories.packages(),
                index: directories.plugin_index(),
                registry,
                client: reqwest::Client::builder()
                    .https_only(true)
                    .connect_timeout(Self::NETWORK_TIMEOUT)
                    .read_timeout(Self::NETWORK_TIMEOUT)
                    .build()
                    .expect("the HTTP client configuration is valid"),
                pinned: directories.pinned_plugins(),
                published: parking_lot::Mutex::default(),
                held: dashmap::DashMap::new(),
                checked: parking_lot::Mutex::default(),
                changes: broadcast::Sender::new(16),
                work: Arc::default(),
            }),
        }
    }

    pub fn with_progress(
        mut self,
        report: impl Fn(Option<PackageProgress>) + Send + Sync + 'static,
    ) -> Self {
        self.progress = Some(Arc::new(report));
        self
    }

    /// Fires when a plugin is installed, updated or removed, when its automatic updates are turned
    /// on or off, and when an update is held back for the permissions it adds.
    pub fn subscribe(&self) -> broadcast::Receiver<()> {
        self.state.changes.subscribe()
    }

    /// Fetches the plugin index and the releases it lists.
    pub async fn refresh(&self) -> Result<(), PackageManagerError> {
        let _work = self.state.work.lock().await;
        polymer_deno::SystemInfo::require_internet()?;
        let (published, ()) = tokio::join!(self.fetch(), self.refresh_resources());
        *self.state.published.lock() = published?;
        Ok(())
    }

    /// The loaded and installed plugins, and those published as of the last refresh.
    pub async fn list(&self) -> Result<Vec<PackageListing>, PackageManagerError> {
        let published = self.state.published.lock().clone();
        let manager = self.clone();
        let mut packages =
            tokio::task::spawn_blocking(move || manager.collect(&published)).await??;
        self.list_resources(&mut packages).await?;
        Ok(packages)
    }

    /// Installs a release in place of any installed version. Calls already running keep the
    /// version they started with.
    pub async fn install(&self, release: PreparedRelease) -> Result<(), PackageManagerError> {
        self.exclusively(move |manager| manager.place(&release))
            .await
    }

    /// Deletes every installed version of a plugin and unloads it.
    pub async fn remove(&self, id: &str) -> Result<(), PackageManagerError> {
        if id.starts_with("resource:") {
            return self.change_resource(id, true).await;
        }
        let id = id.to_owned();
        self.exclusively(move |manager| {
            manager.require_managed(&id)?;
            let archives = manager.archives(&id);
            if archives.is_empty() {
                return Err(PackageManagerError::NotInstalled(id));
            }
            for (path, _) in archives {
                std::fs::remove_file(path)?;
            }
            manager.state.registry.unregister(&id);
            Ok(())
        })
        .await
    }

    /// Runs a change to the installed plugins to completion, one at a time.
    async fn exclusively(
        &self,
        change: impl FnOnce(&Self) -> Result<(), PackageManagerError> + Send + 'static,
    ) -> Result<(), PackageManagerError> {
        let work = self.state.work.clone().lock_owned().await;
        let manager = self.clone();
        tokio::task::spawn_blocking(move || {
            let _work = work;
            change(&manager)?;
            let _ = manager.state.changes.send(());
            Ok(())
        })
        .await?
    }

    /// Does what the user chose, except that a release asking for new permissions is returned
    /// instead of installed, to be passed to [`Self::install`] once the user allows them.
    pub async fn apply(
        &self,
        id: &str,
        action: PackageAction,
    ) -> Result<Option<PreparedRelease>, PackageManagerError> {
        match action {
            PackageAction::Install | PackageAction::Update => {
                if id.starts_with("resource:") {
                    self.change_resource(id, false).await?;
                    return Ok(None);
                }
                let release = self.prepare(id).await?;
                if !release.new_permissions.is_empty() {
                    return Ok(Some(release));
                }
                self.install(release).await?;
            }
            PackageAction::EnableAutoUpdate => self.set_auto_update(id, true).await?,
            PackageAction::DisableAutoUpdate => self.set_auto_update(id, false).await?,
            PackageAction::Remove => self.remove(id).await?,
        }
        Ok(None)
    }

    fn loaded(&self, id: &str) -> Option<Arc<dyn PluginInstance>> {
        self.state.registry.plugin::<dyn PluginInstance>(id)
    }

    fn require_managed(&self, id: &str) -> Result<(), PackageManagerError> {
        match self.loaded(id) {
            Some(plugin)
                if PackageListing::from_loaded(plugin.as_ref(), &self.state.packages).external =>
            {
                Err(PackageManagerError::External(id.to_owned()))
            }
            _ => Ok(()),
        }
    }

    /// The archives in the package directory, or only those signed by a key `trusted` registers.
    fn installed(&self, trusted: Option<&Index>) -> Vec<(PathBuf, PluginHeader)> {
        let mut archives = Vec::new();
        PluginRegistry::search(&self.state.packages, &mut Vec::new(), &mut archives);
        archives
            .into_iter()
            .filter_map(|path| {
                let file = std::fs::read(&path).ok()?;
                let archive = SignedArchive::split(&file).ok()?;
                let header = match trusted {
                    Some(index) => {
                        let id = archive.trusted_comment().ok()?.id;
                        archive.verify(&index.keys(&id)).ok()?
                    }
                    None => PluginHeader::from_archive(archive.archive()).ok()?,
                };
                Some((path, header))
            })
            .collect()
    }

    fn archives(&self, id: &str) -> Vec<(PathBuf, PluginHeader)> {
        let mut archives = self.installed(None);
        archives.retain(|(_, header)| header.id == id);
        archives
    }

    fn collect(
        &self,
        published: &[(IndexEntry, PluginListing)],
    ) -> Result<Vec<PackageListing>, PackageManagerError> {
        let mut packages = self
            .state
            .registry
            .plugins::<dyn PluginInstance>()
            .iter()
            .map(|plugin| PackageListing::from_loaded(plugin.as_ref(), &self.state.packages))
            .map(|package| (package.id.clone(), package))
            .collect::<BTreeMap<_, _>>();
        let index = Index::read(&self.state.index)?;
        for (_, header) in self.installed(Some(&index)) {
            if !header.targets.supports(&polymer_deno::OS_IDENTIFIER) {
                continue;
            }
            let package = packages
                .entry(header.id.clone())
                .or_insert_with(|| PackageListing::from_installed(&header));
            if package
                .installed
                .as_deref()
                .and_then(|v| semver::Version::parse(v).ok())
                .is_none_or(|v| v < header.version)
            {
                package.installed = Some(header.version.to_string());
            }
        }
        for (entry, listing) in published {
            packages
                .entry(listing.id.clone())
                .and_modify(|package| package.publish(entry, listing))
                .or_insert_with(|| PackageListing::from_published(entry, listing));
        }
        for id in self.pinned()? {
            if let Some(package) = packages.get_mut(&id) {
                package.auto_update = false;
            }
        }
        for package in packages.values_mut() {
            let latest = package
                .latest
                .as_deref()
                .and_then(|v| semver::Version::parse(v).ok());
            let installed = package
                .installed
                .as_deref()
                .and_then(|v| semver::Version::parse(v).ok());
            package.update_available =
                !package.external && installed.is_some() && latest > installed;
            if !package.updatable() {
                continue;
            }
            if let Some(held) = self.state.held.get(&package.id)
                && latest.as_ref() == Some(&held.0)
            {
                package.new_permissions.clone_from(&held.1);
            }
        }
        let mut packages = packages
            .into_values()
            .filter(|package| {
                package.latest.is_some() || package.installed.is_some() || package.loaded.is_some()
            })
            .collect::<Vec<_>>();
        packages.sort_by_cached_key(|package| (package.rank(), package.name.to_lowercase()));
        Ok(packages)
    }
}
