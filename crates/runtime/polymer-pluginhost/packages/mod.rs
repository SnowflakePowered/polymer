//! Installing, updating and removing the signed plugin archives Polymer loads.

mod listing;

pub use listing::{PackageAction, PackageListing};

use crate::{
    loading::{PluginRegistry, PluginRegistryError},
    plugin::PluginInstance,
};
use futures_util::future::join_all;
use polymer_distribution::{
    Index, IndexEntry, PluginHeader, PluginListing, Release, RepositoryManifest, SignedArchive,
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::sync::Mutex;

/// Manages the plugin archives in Polymer's package directory against the plugin index.
#[derive(Clone)]
pub struct PackageManager {
    state: Arc<ManagerState>,
}

struct ManagerState {
    packages: PathBuf,
    index: PathBuf,
    scratch: PathBuf,
    registry: PluginRegistry,
    client: reqwest::Client,
    published: Mutex<Vec<(IndexEntry, PluginListing)>>,
}

#[derive(Debug, thiserror::Error)]
pub enum PackageManagerError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("could not reach the plugin repositories: {0}")]
    Http(#[from] reqwest::Error),
    #[error(transparent)]
    Unarchive(#[from] polymer_unarchive::Error),
    #[error(transparent)]
    Distribution(#[from] polymer_distribution::Error),
    #[error(transparent)]
    Load(#[from] PluginRegistryError),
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
    const INDEX_ARCHIVE: &str =
        "https://codeload.github.com/SnowflakePowered/polymer-index/zip/refs/heads/master";

    pub fn new(directories: &polymer_library::Directories, registry: PluginRegistry) -> Self {
        Self {
            state: Arc::new(ManagerState {
                packages: directories.packages(),
                index: directories.plugin_index(),
                scratch: directories.plugin_scratch("polymer-index"),
                registry,
                client: reqwest::Client::builder()
                    .https_only(true)
                    .build()
                    .expect("the HTTP client configuration is valid"),
                published: Mutex::default(),
            }),
        }
    }

    /// Fetches the plugin index and the releases of every repository it lists.
    pub async fn refresh(&self) -> Result<(), PackageManagerError> {
        let mut published = self.state.published.lock().await;
        *published = self.fetch().await?;
        Ok(())
    }

    /// The loaded and installed plugins, and those published as of the last refresh.
    pub async fn list(&self) -> Result<Vec<PackageListing>, PackageManagerError> {
        let published = self.state.published.lock().await.clone();
        let manager = self.clone();
        tokio::task::spawn_blocking(move || manager.collect(&published)).await?
    }

    /// Installs the newest compatible release of a plugin, replacing any installed version.
    pub async fn install(&self, id: &str) -> Result<(), PackageManagerError> {
        let mut published = self.state.published.lock().await;
        if published.is_empty() {
            *published = self.fetch().await?;
        }
        let (listing, release) = published
            .iter()
            .find(|(_, listing)| listing.id == id)
            .and_then(|(_, listing)| {
                Some((listing.clone(), PackageListing::newest(listing)?.clone()))
            })
            .ok_or_else(|| PackageManagerError::Unavailable(id.to_owned()))?;
        let file = self.get(&release.url).await?;
        let manager = self.clone();
        tokio::task::spawn_blocking(move || manager.install_release(&listing, &release, &file))
            .await?
    }

    /// Deletes every installed version of a plugin. It keeps running until Polymer restarts.
    pub async fn remove(&self, id: &str) -> Result<(), PackageManagerError> {
        let _published = self.state.published.lock().await;
        let manager = self.clone();
        let id = id.to_owned();
        tokio::task::spawn_blocking(move || {
            manager.require_managed(&id)?;
            let archives = manager.archives(&id);
            if archives.is_empty() {
                return Err(PackageManagerError::NotInstalled(id));
            }
            archives
                .into_iter()
                .try_for_each(|(path, _)| Ok(std::fs::remove_file(path)?))
        })
        .await?
    }

    pub async fn apply(&self, id: &str, action: PackageAction) -> Result<(), PackageManagerError> {
        match action {
            PackageAction::Install | PackageAction::Update => self.install(id).await,
            PackageAction::Remove => self.remove(id).await,
        }
    }

    /// Installs a downloaded release once its signature and contents check out. A plugin that is
    /// not running yet starts with it; otherwise the release loads when Polymer restarts.
    pub fn install_release(
        &self,
        listing: &PluginListing,
        release: &Release,
        file: &[u8],
    ) -> Result<(), PackageManagerError> {
        self.require_managed(&listing.id)?;
        let index = Index::read(&self.state.index)?;
        let header = SignedArchive::split(file)?.verify(&index.keys(&listing.id))?;
        listing.matches(release, &header)?;
        let path = self
            .state
            .packages
            .join(format!("{}-{}.asar", header.id, header.version));
        let partial = path.with_extension("asar.part");
        if let Some(directory) = path.parent() {
            std::fs::create_dir_all(directory)?;
        }
        std::fs::write(&partial, file)?;
        let placed = PluginRegistry::new()
            .load_archive(&partial, &index)
            .map_err(PackageManagerError::from)
            .and_then(|_| Ok(std::fs::rename(&partial, &path)?));
        if placed.is_err() {
            let _ = std::fs::remove_file(&partial);
        }
        placed?;
        if self.loaded(&listing.id).is_none()
            && let Err(error) = self.state.registry.load_archive(&path, &index)
        {
            std::fs::remove_file(&path)?;
            return Err(error.into());
        }
        for (replaced, _) in self.archives(&listing.id) {
            if replaced != path {
                std::fs::remove_file(replaced)?;
            }
        }
        Ok(())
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
            let package = packages
                .entry(header.id.clone())
                .or_insert_with(|| PackageListing::from_installed(&header));
            package.installed = package.installed.take().max(Some(header.version));
        }
        for (entry, listing) in published {
            packages
                .entry(listing.id.clone())
                .and_modify(|package| package.publish(entry, listing))
                .or_insert_with(|| PackageListing::from_published(entry, listing));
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

    async fn get(&self, url: &str) -> Result<Vec<u8>, reqwest::Error> {
        let response = self.state.client.get(url).send().await?;
        Ok(response.error_for_status()?.bytes().await?.into())
    }

    async fn fetch(&self) -> Result<Vec<(IndexEntry, PluginListing)>, PackageManagerError> {
        let archive = self.get(Self::INDEX_ARCHIVE).await?;
        let manager = self.clone();
        let index = tokio::task::spawn_blocking(move || manager.adopt(&archive)).await??;
        let manifests = join_all(index.entries.iter().map(|entry| self.manifest(entry))).await;
        let mut published = Vec::new();
        let mut failure = None;
        for (entry, manifest) in index.entries.iter().zip(manifests) {
            match manifest {
                Ok(manifest) => published.extend(
                    manifest
                        .plugin
                        .into_iter()
                        .filter(|listing| {
                            entry.publishes(&listing.id) && !index.keys(&listing.id).is_empty()
                        })
                        .map(|listing| (entry.clone(), listing)),
                ),
                Err(error) => {
                    tracing::warn!(repository = entry.repo, %error, "could not read a plugin repository");
                    failure = Some(error);
                }
            }
        }
        match failure {
            Some(error) if published.is_empty() => Err(error),
            _ => Ok(published),
        }
    }

    fn adopt(&self, archive: &[u8]) -> Result<Index, PackageManagerError> {
        let scratch: &Path = &self.state.scratch;
        if scratch.exists() {
            std::fs::remove_dir_all(scratch)?;
        }
        std::fs::create_dir_all(scratch)?;
        let path = scratch.join("index.zip");
        std::fs::write(&path, archive)?;
        let checkout = scratch.join("checkout");
        polymer_unarchive::Archive::open(path)?.extract(
            &checkout,
            polymer_unarchive::ExtractOptions { strip_root: true },
            |_| {},
        )?;
        Ok(Index::adopt(&self.state.index, &checkout)?)
    }

    async fn manifest(
        &self,
        entry: &IndexEntry,
    ) -> Result<RepositoryManifest, PackageManagerError> {
        let url = format!(
            "https://raw.githubusercontent.com/{}/{}/Polymer.toml",
            entry.repo, entry.reference
        );
        let manifest = self.get(&url).await?;
        Ok(RepositoryManifest::parse(&String::from_utf8_lossy(
            &manifest,
        ))?)
    }
}
