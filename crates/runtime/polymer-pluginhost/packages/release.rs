use super::{PackageListing, PackageManager, PackageManagerError, PluginPermission};
use crate::loading::PluginRegistry;
use polymer_distribution::{Index, PluginListing, Release, SignedArchive};
use std::{collections::BTreeSet, path::PathBuf, sync::Arc};

/// A downloaded and verified release that is ready to install.
pub struct PreparedRelease {
    pub listing: PackageListing,
    pub version: semver::Version,
    /// What the release asks for that the installed version does not, or everything it asks for
    /// when the plugin is not installed.
    pub new_permissions: Vec<PluginPermission>,
    /// Whether another version is installed.
    pub update: bool,
    path: PathBuf,
    file: Arc<[u8]>,
}

impl PreparedRelease {
    /// Asks the user to allow the new permissions.
    pub fn permission_request(&self) -> String {
        if self.new_permissions.is_empty() {
            let action = if self.update {
                "Replace the installed version with"
            } else {
                "Install"
            };
            return format!("{action} {} v{}?", self.listing.name, self.version);
        }
        format!(
            "\u{26a0} {} v{} {} permission to:\n{}",
            self.listing.name,
            self.version,
            if self.update {
                "now also asks for"
            } else {
                "asks for"
            },
            PluginPermission::describe(&self.new_permissions),
        )
    }
}

impl PackageManager {
    /// Downloads and verifies the newest compatible release of a plugin.
    pub async fn prepare(&self, id: &str) -> Result<PreparedRelease, PackageManagerError> {
        self.require_managed(id)?;
        if self.state.published.lock().is_empty() {
            self.refresh().await?;
        }
        let (listing, release) = self
            .state
            .published
            .lock()
            .iter()
            .find(|(_, listing)| listing.id == id)
            .and_then(|(_, listing)| {
                Some((listing.clone(), PackageListing::newest(listing)?.clone()))
            })
            .ok_or_else(|| PackageManagerError::Unavailable(id.to_owned()))?;
        polymer_deno::SystemInfo::require_internet()?;
        let file = self.download_release(&release.url).await?;
        let manager = self.clone();
        tokio::task::spawn_blocking(move || manager.inspect(listing, release, file)).await?
    }

    async fn download_release(&self, url: &str) -> Result<Vec<u8>, reqwest::Error> {
        let Some(report) = &self.progress else {
            return self.get(url).await;
        };
        let mut response = self
            .state
            .client
            .get(url)
            .send()
            .await?
            .error_for_status()?;
        let total = response.content_length();
        let mut file = Vec::new();
        let mut last = None;
        while let Some(chunk) = response.chunk().await? {
            file.extend_from_slice(&chunk);
            if last.is_none_or(|time: std::time::Instant| time.elapsed().as_millis() >= 100) {
                report(Some(super::PackageProgress {
                    stage: "Downloading",
                    completed: file.len() as u64,
                    total,
                }));
                last = Some(std::time::Instant::now());
            }
        }
        report(None);
        Ok(file)
    }

    /// Verifies a downloaded release and works out which permissions it adds.
    pub fn inspect(
        &self,
        listing: PluginListing,
        release: Release,
        file: Vec<u8>,
    ) -> Result<PreparedRelease, PackageManagerError> {
        if !listing.targets.supports(&polymer_deno::OS_IDENTIFIER) {
            return Err(PackageManagerError::Unavailable(listing.id));
        }
        let index = Index::read(&self.state.index)?;
        let header = SignedArchive::split(&file)?.verify(&index.keys(&listing.id))?;
        listing.matches(&release, &header)?;
        let mut prepared = self.verified(file, header, &index)?;
        prepared.listing.name = listing.name;
        Ok(prepared)
    }

    pub async fn prepare_archive(
        &self,
        path: PathBuf,
    ) -> Result<PreparedRelease, PackageManagerError> {
        let manager = self.clone();
        tokio::task::spawn_blocking(move || {
            let file = std::fs::read(path)?;
            let archive = SignedArchive::split(&file)?;
            let index = Index::read(&manager.state.index)?;
            let header = archive.verify(&index.keys(&archive.trusted_comment()?.id))?;
            manager.require_managed(&header.id)?;
            manager.verified(file, header, &index)
        })
        .await?
    }

    fn verified(
        &self,
        file: Vec<u8>,
        header: polymer_distribution::PluginHeader,
        index: &Index,
    ) -> Result<PreparedRelease, PackageManagerError> {
        let file: Arc<[u8]> = file.into();
        let path = self
            .state
            .packages
            .join(format!("{}-{}.asar", header.id, header.version));
        let incoming = PluginRegistry::new().load_signed(&path, file.clone(), index, false)?;
        let mut listing = PackageListing::from_loaded(incoming.as_ref(), &self.state.packages);
        listing.latest = listing.loaded.take();
        let granted = self.granted(&listing.id, index);
        let update = granted.is_some();
        Ok(PreparedRelease {
            new_permissions: PluginPermission::declared(incoming.manifest())
                .difference(&granted.unwrap_or_default())
                .cloned()
                .collect(),
            update,
            path,
            version: header.version,
            listing,
            file,
        })
    }

    /// The permissions of the installed version of a plugin, if there is one.
    fn granted(&self, id: &str, index: &Index) -> Option<BTreeSet<PluginPermission>> {
        self.loaded(id)
            .or_else(|| {
                self.archives(id)
                    .into_iter()
                    .filter_map(|(path, _)| PluginRegistry::new().load_archive(path, index).ok())
                    .next()
            })
            .map(|plugin| PluginPermission::declared(plugin.manifest()))
    }

    pub(super) fn place(&self, release: &PreparedRelease) -> Result<(), PackageManagerError> {
        let PreparedRelease {
            listing,
            path,
            file,
            ..
        } = release;
        self.require_managed(&listing.id)?;
        let index = Index::read(&self.state.index)?;
        let partial = path.with_extension("asar.part");
        if let Some(directory) = path.parent() {
            std::fs::create_dir_all(directory)?;
        }
        std::fs::write(&partial, file)?;
        std::fs::rename(&partial, path)?;
        if let Err(error) = self
            .state
            .registry
            .load_signed(path, file.clone(), &index, true)
        {
            std::fs::remove_file(path)?;
            return Err(error.into());
        }
        for (replaced, _) in self.archives(&listing.id) {
            if replaced != *path {
                std::fs::remove_file(replaced)?;
            }
        }
        Ok(())
    }
}
