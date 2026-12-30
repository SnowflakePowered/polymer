mod import;

use super::{PackageListing, PackageManager, PackageManagerError as Error};
use crate::runtime::jobs::PluginJobs;
use crate::{plugin::PluginInstance, runtime::PluginRuntimeHandle};
use polymer_library::jobs::{JobHandle, JobKind, JobOutcome, JobSubject};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::Builder;
use uuid::Uuid;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Resource {
    id: String,
    label: String,
    category: String,
    version: String,
    description: Option<String>,
    homepage: Option<String>,
    #[serde(default)]
    authors: Vec<String>,
    #[serde(default)]
    images: Vec<String>,
    metadata: Option<Value>,
    #[serde(default)]
    executable: bool,
    managed: Option<bool>,
    update_available: Option<bool>,
}

impl Resource {
    fn valid_id(id: &str) -> bool {
        let stem = id.split('.').next().unwrap_or_default();
        let device = matches!(stem, "aux" | "con" | "nul" | "prn")
            || (stem.starts_with("com") || stem.starts_with("lpt"))
                && stem.len() == 4
                && stem.ends_with(|c: char| c.is_ascii_digit());
        !device
            && !stem.is_empty()
            && id.len() <= 180
            && !id.ends_with(['.', ' '])
            && id
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_.- ".contains(&c))
    }

    fn checked(values: Value) -> Result<BTreeMap<String, Self>, Error> {
        let mut entries = BTreeMap::new();
        for item in serde_json::from_value::<Vec<Self>>(values)? {
            let id = item.id.clone();
            if !Self::valid_id(&id) || entries.insert(id.clone(), item).is_some() {
                return Err(Error::Unavailable(id));
            }
        }
        Ok(entries)
    }

    fn listing(
        self,
        owner: &str,
        installed: Option<&Self>,
        pinned: &BTreeSet<String>,
    ) -> PackageListing {
        let id = format!("resource:{owner}:{}", self.id);
        let mut row = PackageListing::new(&id, "resource");
        row.kind = "resource";
        row.managed = installed.unwrap_or(&self).managed != Some(false);
        row.category = Some(self.category);
        row.resource_id = Some(self.id);
        row.owner = Some(owner.to_owned());
        row.name = self.label;
        row.authors = self.authors;
        row.homepage = self.homepage;
        row.description = self.description;
        row.images = self.images;
        row.metadata = self.metadata;
        row.executable = self.executable;
        row.auto_update = row.managed && !pinned.contains(&id);
        row.installed = installed.map(|local| local.version.clone());
        row.update_available = installed.is_some_and(|local| {
            row.managed && self.version != local.version && self.update_available.unwrap_or(true)
        });
        if row.managed || installed.is_none() {
            row.latest = Some(self.version);
        }
        row
    }
}

enum Install<'a> {
    Catalog(&'a Value, &'a Path),
    Import {
        source: PathBuf,
        bundled: bool,
        replace: bool,
    },
}

struct Provider<'a> {
    progress: Option<&'a super::ProgressCallback>,
    runtime: &'a PluginRuntimeHandle,
    plugin: Arc<dyn PluginInstance>,
    root: PathBuf,
    index: PathBuf,
}

impl Provider<'_> {
    async fn call(
        &self,
        name: &str,
        arguments: Vec<Value>,
        job: Option<Arc<JobHandle>>,
    ) -> Result<Value, Error> {
        let result = self
            .runtime
            .invoke_generic(
                self.plugin.clone(),
                &[name.into()],
                arguments,
                self.runtime.cancellation_token(),
                job,
            )
            .await?;
        Ok(result.value)
    }

    async fn refresh(&self) -> Result<(), Error> {
        polymer_deno::SystemInfo::require_internet()?;
        let installed = self.call("onListResources", vec![], None).await?;
        let query = json!({"kind":"resource", "installed":installed});
        let index = self.call("onCheckUpdates", vec![query], None).await?;
        Resource::checked(index.clone())?;
        let index = json!({"version": self.plugin.version(), "entries": index});
        let partial = self.index.with_extension("part");
        tokio::fs::create_dir_all(&self.root).await?;
        tokio::fs::write(&partial, serde_json::to_vec(&index)?).await?;
        tokio::fs::rename(partial, &self.index).await?;
        Ok(())
    }

    async fn published(&self) -> Result<Value, Error> {
        match tokio::fs::read(&self.index).await {
            Ok(bytes) => {
                let mut index: Value = serde_json::from_slice(&bytes)?;
                if index["version"] == self.plugin.version() {
                    Ok(index["entries"].take())
                } else {
                    Ok(json!([]))
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!([])),
            Err(e) => Err(e.into()),
        }
    }

    async fn list(&self, pinned: &BTreeSet<String>) -> Result<Vec<PackageListing>, Error> {
        let mut installed = Resource::checked(self.call("onListResources", vec![], None).await?)?;
        let mut rows = Vec::new();
        let published = match self.published().await.and_then(Resource::checked) {
            Ok(entries) => entries,
            Err(error) => {
                tracing::warn!(plugin = self.plugin.id(), %error, "ignoring invalid resource catalog");
                BTreeMap::new()
            }
        };
        for (id, item) in published {
            rows.push(item.listing(self.plugin.id(), installed.remove(&id).as_ref(), pinned));
        }
        for item in installed.into_values() {
            let mut row = item.listing(self.plugin.id(), None, pinned);
            row.installed = row.latest.take();
            row.auto_update = false;
            rows.push(row);
        }
        let hosts = &self.plugin.manifest()["plugin"]["permissions"]["net"]["allowed-hosts"];
        for row in &mut rows {
            row.images.retain(|image| {
                url::Url::parse(image).is_ok_and(|url| {
                    url.scheme() == "https"
                        && hosts.as_array().is_some_and(|hosts| {
                            hosts.iter().any(|host| host.as_str() == url.host_str())
                        })
                })
            });
        }
        rows.sort_by_cached_key(|row| (row.rank(), row.name.to_lowercase()));
        Ok(rows)
    }

    async fn change(&self, id: &str, remove: bool) -> Result<(), Error> {
        let local = Resource::checked(self.call("onListResources", vec![], None).await?)?;
        if remove {
            let item = local
                .get(id)
                .ok_or_else(|| Error::NotInstalled(id.into()))?;
            let target = self.root.join(&item.id);
            let _lease = polymer_vfs::ExclusiveResourceKey::HostPath(target.clone())
                .acquire()
                .map_err(std::io::Error::other)?;
            tokio::fs::remove_dir_all(target).await?;
            return Ok(());
        }
        let index = self.published().await?;
        let mut entries = Resource::checked(index.clone())?;
        let item = entries
            .remove(id)
            .ok_or_else(|| Error::Unavailable(id.into()))?;
        let candidate = index
            .as_array()
            .and_then(|items| items.iter().find(|entry| entry["id"] == id))
            .filter(|entry| entry["kind"] == "resource")
            .ok_or_else(|| Error::Unavailable(id.into()))?;
        let target = self.root.join(&item.id);
        if target.exists()
            && local
                .get(id)
                .is_none_or(|resource| resource.managed == Some(false))
        {
            return Err(Error::External(id.into()));
        }
        if local
            .get(id)
            .is_some_and(|current| current.version == item.version)
        {
            return Ok(());
        }
        self.stage(Install::Catalog(candidate, &target), &item.label)
            .await?;
        Ok(())
    }

    async fn stage(&self, install: Install<'_>, label: &str) -> Result<String, Error> {
        let jobs = PluginJobs {
            store: self.runtime.jobs().cloned(),
            plugin: self.plugin.id().into(),
        };
        let job = jobs
            .start(
                JobKind::Plugin,
                format!("Installing {label}"),
                JobSubject::default(),
                None,
            )
            .await;
        let work = self.populate(install, job.clone());
        let outcome = if let (Some(report), Some(store), Some(root)) =
            (self.progress, jobs.store, &job)
        {
            let mut events = store.subscribe();
            tokio::pin!(work);
            loop {
                tokio::select! {
                    result = &mut work => break result,
                    event = events.recv() => {
                        let Ok(event) = event else { continue };
                        if event.id == root.id() || event.parent == Some(root.id()) {
                            report(event.completed.map(|completed| super::PackageProgress {
                                stage: if event.kind == JobKind::Download { "Downloading" } else { "Extracting" },
                                completed,
                                total: event.total,
                            }));
                        }
                    }
                }
            }
        } else {
            work.await
        };
        if let Some(report) = self.progress {
            report(None);
        }
        if let Some(job) = job {
            job.settle(outcome.as_ref().map(|_| JobOutcome::completed(None)))
                .await
                .map_err(std::io::Error::other)?;
        }
        outcome
    }

    async fn populate(
        &self,
        install: Install<'_>,
        job: Option<Arc<JobHandle>>,
    ) -> Result<String, Error> {
        tokio::fs::create_dir_all(&self.root).await?;
        let staging = Builder::new().prefix(".stage-").tempdir_in(&self.root)?;
        let stage = staging.path().file_name().unwrap().to_string_lossy();
        let (target, replace) = match install {
            Install::Catalog(candidate, target) => {
                self.call(
                    "onFetchUpdate",
                    vec![candidate.clone(), json!({"stage":stage})],
                    job,
                )
                .await?;
                (target.to_owned(), true)
            }
            Install::Import {
                source,
                bundled,
                replace,
            } => {
                let item = self.import(source, bundled, &stage, job).await?;
                (self.root.join(item.id), replace)
            }
        };
        let id = target.file_name().unwrap().to_string_lossy().into_owned();
        tokio::task::spawn_blocking(move || Self::promote(staging.path(), &target, replace))
            .await??;
        Ok(id)
    }

    fn promote(staging: &Path, target: &Path, allow_replace: bool) -> Result<(), Error> {
        if std::fs::read_dir(staging)?.next().is_none() {
            return Err(Error::Unavailable("empty resource".into()));
        }
        let previous = target.with_file_name(format!(".previous-{}", Uuid::new_v4()));
        let _lease = polymer_vfs::ExclusiveResourceKey::HostPath(
            target
                .parent()
                .ok_or_else(|| Error::Unavailable("invalid resource directory".into()))?
                .to_owned(),
        )
        .acquire()
        .map_err(std::io::Error::other)?;
        let replace = target.try_exists()?;
        if replace && !allow_replace {
            return Err(Error::Exists(
                target.file_name().unwrap().to_string_lossy().into_owned(),
            ));
        }
        if replace {
            std::fs::rename(target, &previous)?;
        }
        if let Err(error) = std::fs::rename(staging, target) {
            if replace {
                std::fs::rename(&previous, target)?;
            }
            return Err(error.into());
        }
        if replace {
            let _ = std::fs::remove_dir_all(previous);
        }
        Ok(())
    }
}

impl PackageManager {
    pub(crate) fn with_runtime(mut self, runtime: PluginRuntimeHandle) -> Self {
        self.runtime = Some(runtime);
        self
    }

    fn providers(&self) -> Vec<Provider<'_>> {
        let Some(runtime) = &self.runtime else {
            return vec![];
        };
        self.state
            .registry
            .plugins::<dyn PluginInstance>()
            .into_iter()
            .filter(|plugin| plugin.manifest()["plugin"]["resources"] == true)
            .map(|plugin| Provider {
                runtime,
                progress: self.progress.as_ref(),
                root: self.state.directories.plugin_resources(plugin.id()),
                index: self
                    .state
                    .directories
                    .plugin_database(plugin.id())
                    .with_file_name(format!("resources-{}.json", *polymer_deno::OS_IDENTIFIER)),
                plugin,
            })
            .collect()
    }

    fn provider(&self, owner: &str) -> Result<Provider<'_>, Error> {
        self.providers()
            .into_iter()
            .find(|p| p.plugin.id() == owner)
            .ok_or_else(|| Error::Unavailable(owner.into()))
    }

    pub async fn resources_for(
        &self,
        owner: &str,
        refresh: bool,
    ) -> Result<Vec<PackageListing>, Error> {
        let provider = self.provider(owner)?;
        let _lock = self.state.resource_work.lock().await;
        if refresh {
            provider.refresh().await?;
        }
        provider.list(&self.pinned()?).await
    }

    pub(super) async fn refresh_resources(&self) {
        let _lock = self.state.resource_work.lock().await;
        for provider in self.providers() {
            if polymer_deno::SystemInfo::require_internet().is_err() {
                break;
            }
            if let Err(error) = provider.refresh().await {
                tracing::warn!(plugin = provider.plugin.id(), %error, "could not refresh resources");
            }
        }
    }

    pub(super) async fn list_resources(
        &self,
        packages: &mut Vec<PackageListing>,
    ) -> Result<(), Error> {
        let _lock = self.state.resource_work.lock().await;
        let pinned = self.pinned()?;
        for provider in self.providers() {
            if let Some(row) = packages
                .iter_mut()
                .find(|row| row.id == provider.plugin.id())
            {
                row.can_import = provider
                    .runtime
                    .exports(provider.plugin.id())
                    .await
                    .is_ok_and(|exports| exports.contains("onImportResource"));
            }
            match provider.list(&pinned).await {
                Ok(rows) => packages.extend(rows),
                Err(error) => {
                    tracing::warn!(plugin = provider.plugin.id(), %error, "could not list resources")
                }
            }
        }
        Ok(())
    }

    pub async fn change_resource(&self, key: &str, remove: bool) -> Result<(), Error> {
        let _lock = self.state.resource_work.lock().await;
        if !remove {
            polymer_deno::SystemInfo::require_internet()?;
        }
        let (owner, id) = key
            .strip_prefix("resource:")
            .and_then(|s| s.split_once(':'))
            .ok_or_else(|| Error::Unavailable(key.into()))?;
        self.provider(owner)?.change(id, remove).await?;
        let _ = self.state.changes.send(());
        Ok(())
    }
}
