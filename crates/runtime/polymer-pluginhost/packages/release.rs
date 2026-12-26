use super::{PackageListing, PackageManager, PackageManagerError, PluginPermission};
use crate::loading::PluginRegistry;
use polymer_distribution::{Index, PluginListing, Release, SignedArchive};
use std::{collections::BTreeSet, path::PathBuf, sync::Arc};

/// A downloaded and verified release that is ready to install.
pub struct PreparedRelease {
    pub listing: PluginListing,
    pub release: Release,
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
        format!(
            "\u{26a0} {} v{} {} permission to:\n{}",
            self.listing.name,
            self.release.version,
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
        let file = self.get(&release.url).await?;
        let manager = self.clone();
        tokio::task::spawn_blocking(move || manager.inspect(listing, release, file)).await?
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
        let file: Arc<[u8]> = file.into();
        let path = self
            .state
            .packages
            .join(format!("{}-{}.asar", header.id, header.version));
        let incoming = PluginRegistry::new().load_signed(&path, file.clone(), &index, false)?;
        let granted = self.granted(&listing.id, &index);
        let update = granted.is_some();
        Ok(PreparedRelease {
            new_permissions: PluginPermission::declared(incoming.manifest())
                .difference(&granted.unwrap_or_default())
                .cloned()
                .collect(),
            update,
            path,
            release,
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
