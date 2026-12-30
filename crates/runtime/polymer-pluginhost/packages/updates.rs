use super::{PackageListing, PackageManager, PackageManagerError, PreparedRelease};
use polymer_deno::SystemInfo;
use std::{collections::BTreeSet, time::Duration};
use tokio::time::Instant;

impl PackageManager {
    const CHECK_INTERVAL: Duration = Duration::from_hours(24);

    /// Installs new releases as they are published, until dropped.
    pub async fn keep_updated(&self) {
        loop {
            let checked = *self.state.checked.lock();
            if let Some(checked) = checked {
                tokio::time::sleep_until(checked + Self::CHECK_INTERVAL).await;
            }
            SystemInfo::wait_for_internet().await;
            let result = self.auto_update().await;
            if SystemInfo::require_internet().is_err() {
                continue;
            }
            if let Err(error) = result {
                tracing::warn!(%error, "could not update plugins");
            }
            *self.state.checked.lock() = Some(Instant::now());
        }
    }

    async fn auto_update(&self) -> Result<(), PackageManagerError> {
        if let Err(error) = self.refresh().await {
            tracing::warn!(%error, "could not refresh plugin index");
        }
        self.update_where(|package| package.auto_update).await?;
        Ok(())
    }

    /// Installs every available update except those that ask for new permissions, which only
    /// [`Self::install`] installs. Returns the IDs of the updated plugins.
    pub async fn update(&self) -> Result<Vec<String>, PackageManagerError> {
        self.update_where(|_| true).await
    }

    async fn update_where(
        &self,
        included: impl Fn(&PackageListing) -> bool,
    ) -> Result<Vec<String>, PackageManagerError> {
        SystemInfo::require_internet()?;
        let mut updated = Vec::new();
        let mut failure = None;
        for package in self.list().await? {
            if !package.updates_unattended() || !included(&package) {
                continue;
            }
            SystemInfo::require_internet()?;
            let outcome = if package.owner.is_some() {
                self.change_resource(&package.id, false).await.map(|_| true)
            } else {
                match self.prepare(&package.id).await {
                    Ok(release) => self.install_unattended(release).await,
                    Err(error) => Err(error),
                }
            };
            match outcome {
                Ok(true) => updated.push(package.id),
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(plugin = %package.id, %error, "could not update a plugin");
                    failure = Some(error);
                }
            }
        }
        failure.map_or(Ok(updated), Err)
    }

    /// Installs an update unless it asks for new permissions, in which case it is held back until
    /// the user allows them. Returns whether it was installed.
    pub async fn install_unattended(
        &self,
        release: PreparedRelease,
    ) -> Result<bool, PackageManagerError> {
        if release.new_permissions.is_empty() {
            self.install(release).await?;
            return Ok(true);
        }
        self.state.held.insert(
            release.listing.id,
            (release.version, release.new_permissions),
        );
        let _ = self.state.changes.send(());
        Ok(false)
    }

    /// Chooses whether new releases of a plugin install by themselves.
    pub async fn set_auto_update(
        &self,
        id: &str,
        enabled: bool,
    ) -> Result<(), PackageManagerError> {
        if id.contains(['\n', '\r']) {
            return Err(PackageManagerError::Unavailable(id.into()));
        }
        let id = id.to_owned();
        self.exclusively(move |manager| {
            let mut pinned = manager.pinned()?;
            if enabled {
                pinned.remove(&id);
            } else {
                pinned.insert(id);
            }
            let partial = manager.state.pinned.with_extension("part");
            std::fs::write(&partial, Vec::from_iter(pinned).join("\n"))?;
            Ok(std::fs::rename(partial, &manager.state.pinned)?)
        })
        .await
    }

    pub(super) fn pinned(&self) -> Result<BTreeSet<String>, PackageManagerError> {
        match std::fs::read_to_string(&self.state.pinned) {
            Ok(pinned) => Ok(pinned.lines().map(str::to_owned).collect()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeSet::new()),
            Err(error) => Err(error.into()),
        }
    }
}
