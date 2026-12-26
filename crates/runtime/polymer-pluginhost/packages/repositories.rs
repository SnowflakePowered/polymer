use super::{PackageIcon, PackageManager, PackageManagerError};
use polymer_distribution::{Index, IndexEntry, PluginListing, PublishedIndex, PublishedRepository};

impl PackageManager {
    const INDEX: &str = "https://plugin-index.polymer.gg/index.json";

    pub(super) async fn get(&self, url: &str) -> Result<Vec<u8>, reqwest::Error> {
        let response = self.state.client.get(url).send().await?;
        Ok(response.error_for_status()?.bytes().await?.into())
    }

    /// Reads or downloads the image at [`super::PackageListing::icon`] or one of its images.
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
        let published = PublishedIndex::parse(&self.get(Self::INDEX).await?)?;
        let mut repositories = Vec::new();
        for repository in published.repositories {
            match repository.entry() {
                Ok(entry) => repositories.push((entry, repository)),
                Err(error) => tracing::warn!(%error, "could not read a plugin index entry"),
            }
        }
        let manager = self.clone();
        tokio::task::spawn_blocking(move || manager.adopt(&repositories)).await?
    }

    fn adopt(
        &self,
        repositories: &[(IndexEntry, PublishedRepository)],
    ) -> Result<Vec<(IndexEntry, PluginListing)>, PackageManagerError> {
        let entries = repositories
            .iter()
            .map(|(entry, _)| entry.clone())
            .collect::<Vec<_>>();
        let index = Index::adopt(&self.state.index, &entries)?;
        let mut published = Vec::new();
        let mut failure = None;
        for (entry, repository) in repositories {
            match repository.manifest() {
                Ok(manifest) => published.extend(
                    manifest
                        .plugin
                        .into_iter()
                        .filter(|listing| {
                            listing.targets.supports(&polymer_deno::OS_IDENTIFIER)
                                && entry.publishes(&listing.id)
                                && !index.keys(&listing.id).is_empty()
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
            Some(error) if published.is_empty() => Err(error.into()),
            _ => Ok(published),
        }
    }
}
