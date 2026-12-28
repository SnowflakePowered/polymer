use super::{VitaPfs, handle::PfsHandle};
use crate::{
    BoxFuture, Error, InstallResult, KeyStoreStorage, Metadata, MountableStorage, ReadDir, Storage,
    StorageFile, VolumeStorage,
};
use std::{
    collections::HashMap,
    fmt, io,
    path::Path,
    sync::{Arc, OnceLock},
};
use tokio::io::AsyncRead;

struct Mount {
    title: String,
    image: OnceLock<Result<Arc<VitaPfs>, Error>>,
}

pub(crate) struct PfsOverlay {
    storage: Arc<dyn VolumeStorage>,
    licenses: KeyStoreStorage,
    mounts: HashMap<String, Mount>,
}

impl PfsOverlay {
    pub(crate) async fn new(
        storage: Arc<dyn VolumeStorage>,
        licenses: KeyStoreStorage,
    ) -> Result<Self, Error> {
        let mut mounts = HashMap::new();
        for (component, _) in storage.artifacts().components().await? {
            if component.root.starts_with("ux0/")
                && storage.exists(&format!("{}/sce_pfs/files.db", component.root))
            {
                mounts.insert(
                    component.root,
                    Mount {
                        title: component.title,
                        image: OnceLock::new(),
                    },
                );
            }
        }
        Ok(Self {
            storage,
            licenses,
            mounts,
        })
    }

    fn locate<'a>(&self, path: &'a str) -> Option<(&Mount, &'a str, &'a str)> {
        let depth = if path.starts_with("ux0/addcont/") {
            3
        } else {
            2
        };
        let end = path
            .match_indices('/')
            .nth(depth)
            .map_or(path.len(), |(index, _)| index);
        let root = &path[..end];
        Some((
            self.mounts.get(root)?,
            root,
            path.get(end + 1..).unwrap_or_default(),
        ))
    }

    fn image<'a>(&self, mount: &'a Mount, root: &str) -> Result<&'a Arc<VitaPfs>, Error> {
        mount
            .image
            .get_or_init(|| {
                VitaPfs::open(&*self.storage, &self.licenses, root, &mount.title).map(Arc::new)
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    pub(super) fn denied(path: &str) -> Error {
        Error::io(Path::new(path), io::ErrorKind::PermissionDenied.into())
    }
}

impl fmt::Debug for PfsOverlay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PfsOverlay")
            .field("mounts", &self.mounts.len())
            .finish()
    }
}

impl Storage for PfsOverlay {
    fn claims(&self, path: &str) -> bool {
        self.locate(path).is_some() || self.licenses.claims(path)
    }

    fn exists(&self, path: &str) -> bool {
        self.metadata(path).is_ok()
    }

    fn metadata(&self, path: &str) -> Result<Metadata, Error> {
        let Some((mount, root, relative)) = self.locate(path) else {
            return self.licenses.metadata(path);
        };
        if relative.is_empty() {
            return self.storage.metadata(path);
        }
        let missing = || Error::io(Path::new(path), io::ErrorKind::NotFound.into());
        let image = self.image(mount, root).map_err(|_| missing())?;
        if let Some(file) = image.files.get(relative) {
            return Ok(Metadata {
                len: file.size,
                ..self.storage.metadata(path)?
            });
        }
        if image.directories.contains(relative) {
            return self.storage.metadata(path);
        }
        Err(missing())
    }

    fn read_dir(&self, path: &str, recursive: bool) -> Result<ReadDir<'_>, Error> {
        if self.locate(path).is_none() {
            return self.licenses.read_dir(path, recursive);
        }
        if recursive {
            return ReadDir::recursive(self, path);
        }
        self.metadata(path)?;
        Ok(ReadDir::surface(
            self.storage.read_dir(path, false)?.filter_map(|mut entry| {
                entry.metadata = self.metadata(&entry.path).ok()?;
                Some(entry)
            }),
        ))
    }

    fn open(&self, path: &str, write: bool) -> Result<Arc<dyn StorageFile>, Error> {
        let Some((mount, root, relative)) = self.locate(path) else {
            return self.licenses.open(path, write);
        };
        if write {
            return Err(Self::denied(path));
        }
        let image = self.image(mount, root)?;
        let file = image
            .files
            .get(relative)
            .ok_or_else(|| Error::io(Path::new(path), io::ErrorKind::NotFound.into()))?;
        PfsHandle::open(self.storage.open(path, false)?, image, file)
    }

    fn create_dir_all(&self, path: &str) -> Result<(), Error> {
        Err(Self::denied(path))
    }
    fn create(&self, path: &str) -> Result<Arc<dyn StorageFile>, Error> {
        Err(Self::denied(path))
    }
    fn remove(&self, path: &str) -> Result<(), Error> {
        Err(Self::denied(path))
    }
    fn install_file<'a>(
        &'a self,
        _: Box<dyn AsyncRead + Send + Unpin>,
        dest: &str,
    ) -> BoxFuture<'a, Result<InstallResult, Error>> {
        let error = Self::denied(dest);
        Box::pin(async move { Err(error) })
    }
}

impl MountableStorage for PfsOverlay {
    fn rename(&self, from: &str, _: &str) -> Result<(), Error> {
        Err(Self::denied(from))
    }
    fn truncate(&self, path: &str, _: u64) -> Result<(), Error> {
        Err(Self::denied(path))
    }
    fn sync(&self, _: &str) -> Result<(), Error> {
        Ok(())
    }
}
