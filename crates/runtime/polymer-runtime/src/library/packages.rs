use polymer_consolestorage::installable::FileTitle;
use polymer_library::{GameCatalog, ImportOrigin, LibrarySource, keys::KeyStore};
use polymer_scraping::{Ingestor, Package, ScrapingError};
use std::path::{Path, PathBuf};

pub(crate) struct LibraryPackages {
    pub games: Vec<Package>,
    file: Option<FileSource>,
}

struct FileSource {
    host: PathBuf,
    platform: String,
    stamp: String,
    title: FileTitle,
}

impl From<Package> for LibraryPackages {
    fn from(game: Package) -> Self {
        Self {
            games: vec![game],
            file: None,
        }
    }
}

impl LibraryPackages {
    pub async fn identify(
        path: &Path,
        platform: Option<String>,
        parent: Option<uuid::Uuid>,
        key_root: &Path,
    ) -> Result<Result<Self, ScrapingError>, String> {
        let path = path.to_owned();
        let identified = tokio::task::spawn_blocking(move || {
            Ingestor::identify(&path, platform.as_deref(), parent)
        })
        .await
        .map_err(|error| error.to_string())?;
        let mut games = match identified {
            Ok(games) => games,
            Err(error) => return Ok(Err(error)),
        };
        let [package] = games.as_mut_slice() else {
            return Ok(Ok(Self { games, file: None }));
        };
        if !FileTitle::supports(&package.platform) {
            return Ok(Ok(Self { games, file: None }));
        }
        let platform = package.platform.clone();
        let host = package.uri.host_path().map_err(|e| e.to_string())?;
        let stamp = LibrarySource::stamp([host.clone()]);
        let store = KeyStore::open(key_root).await.map_err(|e| e.to_string())?;
        let keys = store.for_platform(&platform).map_err(|e| e.to_string())?;
        let mut title = FileTitle::locate(&platform, &host, &keys)
            .await
            .map_err(|e| e.to_string())?;
        if stamp != LibrarySource::stamp([host.clone()]) {
            return Err("Package changed during import".into());
        }
        if let Some(id) = title.application.clone() {
            package.file_application(id, title.serial.take(), title.digest.clone());
        } else {
            games.clear();
        }
        Ok(Ok(Self {
            games,
            file: Some(FileSource {
                host,
                platform,
                stamp,
                title,
            }),
        }))
    }

    pub async fn record(
        &self,
        catalog: &GameCatalog,
        origin: ImportOrigin,
    ) -> Result<Option<(&str, usize)>, polymer_library::GameCatalogError> {
        let Some(FileSource {
            host,
            platform,
            stamp,
            title,
        }) = &self.file
        else {
            return Ok(None);
        };
        catalog
            .replace_package_addons(host, platform, stamp, title, origin)
            .await?;
        Ok(title
            .application
            .is_none()
            .then_some((platform.as_str(), title.addons.len())))
    }
}
