use super::{Error, Install, PackageListing, PackageManager, Provider, Resource};
use polymer_library::jobs::{JobHandle, JobProgress};
use polymer_pluginmanifest::PackageSource;
use polymer_unarchive::{Archive, ExtractOptions, Format};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

struct Source {
    path: PathBuf,
    _temporary: Option<tempfile::TempDir>,
}

impl Source {
    async fn vita_theme(path: PathBuf, keys: PathBuf) -> Result<Self, Error> {
        use polymer_consolestorage::impls::vita::VitaTheme;
        let theme = tokio::task::spawn_blocking(move || VitaTheme::open(&path))
            .await?
            .map_err(|error| Error::Import(error.to_string()))?;
        let keys = polymer_library::keys::KeyStore::open(keys)
            .await
            .and_then(|store| store.for_platform("SONY_PSV"))
            .map_err(|error| Error::Import(error.to_string()))?;
        let license = theme
            .license(&keys)
            .await
            .map_err(|error| Error::Import(error.to_string()))?;
        let temp = tokio::task::spawn_blocking(move || theme.extract(license))
            .await?
            .map_err(|error| Error::Import(error.to_string()))?;
        Ok(Self {
            path: temp.path().to_owned(),
            _temporary: Some(temp),
        })
    }

    fn open(path: PathBuf, job: Option<&Arc<JobHandle>>) -> Result<Self, Error> {
        if path.is_dir() {
            return Ok(Self {
                path,
                _temporary: None,
            });
        }
        let archive = Archive::open(path)?;
        if archive.format() != Format::Zip {
            return Err(Error::Import("select a ZIP archive or directory".into()));
        }
        let temp = tempfile::tempdir()?;
        let reporter = job.map(JobHandle::reporter);
        archive.extract(
            temp.path(),
            ExtractOptions { strip_root: false },
            |progress| {
                if let Some(report) = &reporter {
                    report(JobProgress {
                        completed: Some(progress.completed),
                        total: Some(progress.total),
                        ..Default::default()
                    });
                }
            },
        )?;
        Ok(Self {
            path: temp.path().to_owned(),
            _temporary: Some(temp),
        })
    }

    fn bundled(package: &PackageSource, path: &Path) -> Result<Self, Error> {
        let relative = PackageSource::relative(path)?;
        if let Some(path) = package.host_path(&relative)? {
            return Self::open(path, None);
        }
        let PackageSource::Archive(archive) = package else {
            unreachable!()
        };
        let prefix = format!("{relative}/");
        let temp = tempfile::tempdir()?;
        for file in archive.files().filter(|name| name.starts_with(&prefix)) {
            let child = PackageSource::relative(Path::new(&file[prefix.len()..]))?;
            let dest = temp.path().join(child);
            std::fs::create_dir_all(dest.parent().unwrap())?;
            std::fs::write(dest, package.read(file)?)?;
        }
        Ok(Self {
            path: temp.path().to_owned(),
            _temporary: Some(temp),
        })
    }
}

impl Provider<'_> {
    pub(super) async fn import(
        &self,
        source: PathBuf,
        bundled: bool,
        stage: &str,
        job: Option<Arc<JobHandle>>,
    ) -> Result<Resource, Error> {
        let name = source
            .file_name()
            .ok_or_else(|| Error::Import("missing source name".into()))?
            .to_string_lossy()
            .into_owned();
        let plugin = self.plugin.clone();
        let progress = job.clone();
        let input = if !bundled
            && plugin.manifest()["theme"]["resource-format"] == "vita-theme"
            && source
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pkg"))
        {
            Source::vita_theme(source, self.runtime.directories().keys()).await?
        } else {
            tokio::task::spawn_blocking(move || {
                if bundled {
                    Source::bundled(plugin.module_loader().source(), &source)
                } else {
                    Source::open(source, progress.as_ref())
                }
            })
            .await??
        };
        let arguments = vec![
            json!({"__grant": input.path}),
            json!({"stage": stage, "name": name}),
        ];
        let result = self.call("onImportResource", arguments, job).await?;
        let item: Resource = serde_json::from_value(result)?;
        if !Resource::valid_id(&item.id) || item.managed != Some(false) {
            return Err(Error::Import(
                "expected a local resource with a valid ID".into(),
            ));
        }
        Ok(item)
    }
}

impl PackageManager {
    pub async fn import_resource(
        &self,
        owner: &str,
        source: PathBuf,
        bundled: bool,
        replace: bool,
    ) -> Result<PackageListing, Error> {
        let _lock = self.state.resource_work.lock().await;
        let provider = self.provider(owner)?;
        if !provider
            .runtime
            .exports(owner)
            .await?
            .contains("onImportResource")
        {
            return Err(Error::Import(format!("{owner} cannot import resources")));
        }
        let label = source
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let id = provider
            .stage(
                Install::Import {
                    source,
                    bundled,
                    replace,
                },
                &label,
            )
            .await?;
        let _ = self.state.changes.send(());
        provider
            .list(&self.pinned()?)
            .await?
            .into_iter()
            .find(|row| row.resource_id.as_deref() == Some(&id))
            .ok_or_else(|| Error::Import(format!("{owner} did not list the imported resource")))
    }
}
