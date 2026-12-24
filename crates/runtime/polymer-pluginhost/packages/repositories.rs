use super::{PackageIcon, PackageManager, PackageManagerError};
use futures_util::future::join_all;
use polymer_distribution::{Index, IndexEntry, PluginListing, RepositoryManifest};
use std::path::Path;

impl PackageManager {
    const INDEX_ARCHIVE: &str =
        "https://codeload.github.com/SnowflakePowered/polymer-index/zip/refs/heads/master";

    pub(super) async fn get(&self, url: &str) -> Result<Vec<u8>, reqwest::Error> {
        let response = self.state.client.get(url).send().await?;
        Ok(response.error_for_status()?.bytes().await?.into())
    }

    /// Reads or downloads the image at [`super::PackageListing::icon`].
    pub async fn icon(&self, icon: PackageIcon) -> Result<Vec<u8>, PackageManagerError> {
        match icon {
            PackageIcon::Packaged(source, path) => {
                tokio::task::spawn_blocking(move || Ok(source.read(&path)?.into_owned())).await?
            }
            PackageIcon::Published(url) => Ok(self.get(&url).await?),
        }
    }

    pub(super) async fn fetch(
        &self,
    ) -> Result<Vec<(IndexEntry, PluginListing)>, PackageManagerError> {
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
        let manifest = self.get(&entry.file("Polymer.toml")).await?;
        Ok(RepositoryManifest::parse(&String::from_utf8_lossy(
            &manifest,
        ))?)
    }
}
