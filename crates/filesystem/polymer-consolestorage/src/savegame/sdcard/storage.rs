use super::{CardSession, RawImage};
use crate::{
    BoxFuture, EntryKind, Error, FolderCodec, InstallResult, MemoryCardSession, MemoryCardView,
    Metadata, MountableStorage, ReadDir, Storage, StorageFile,
};
use parking_lot::Mutex;
use std::{
    fmt,
    io::{Read, Seek, SeekFrom, Write},
    sync::Arc,
};

#[derive(Default)]
pub(super) enum SessionImage {
    #[default]
    Unmounted,
    Mounted(RawImage),
    Closed,
}

impl MemoryCardSession for CardSession {
    fn directory(&self) -> Option<(&Arc<tempfile::TempDir>, u64)> {
        Some((&self.tree, self.capacity))
    }

    fn view(&self, codec: Option<Arc<dyn FolderCodec>>) -> Result<MemoryCardView, Error> {
        if codec.is_some() {
            return Err(Error::Unsupported("expected a raw SD card mount".into()));
        }
        let mut image = self.image.lock();
        match &*image {
            SessionImage::Unmounted => {
                *image =
                    SessionImage::Mounted(self.mount().map_err(|e| Error::io(&self.state, e))?);
            }
            SessionImage::Mounted(_) => {}
            SessionImage::Closed => return Err(Error::Unsupported("SD session finalized".into())),
        }
        MemoryCardView::new(
            Arc::new(CardStorage {
                image: self.image.clone(),
                metadata: Metadata {
                    kind: EntryKind::File,
                    len: self.capacity,
                    mtime: jiff::Timestamp::now(),
                },
            }),
            "",
        )
    }

    fn finish(&self, _: Option<&MemoryCardView>, _: bool) -> Result<(), Error> {
        let mut image = self.image.lock();
        if let SessionImage::Mounted(raw) = &*image {
            raw.sync_all().map_err(|e| Error::io(&self.state, e))?;
        }
        *image = SessionImage::Closed;
        self.recover().map_err(|e| Error::io(&self.state, e))
    }
}

#[derive(Clone)]
struct CardStorage {
    image: Arc<Mutex<SessionImage>>,
    metadata: Metadata,
}

impl fmt::Debug for CardStorage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CardStorage")
            .field("metadata", &self.metadata)
            .finish()
    }
}

impl Storage for CardStorage {
    fn claims(&self, path: &str) -> bool {
        path.is_empty()
    }
    fn exists(&self, path: &str) -> bool {
        self.claims(path)
    }
    fn metadata(&self, path: &str) -> Result<Metadata, Error> {
        if !self.claims(path) {
            return Err(Error::not_found(path));
        }
        Ok(self.metadata)
    }
    fn open(&self, path: &str, write: bool) -> Result<Arc<dyn StorageFile>, Error> {
        if !self.claims(path) {
            return Err(Error::not_found(path));
        }
        Ok(Arc::new(CardFile {
            storage: self.clone(),
            write,
        }))
    }
    fn read_dir(&self, path: &str, _: bool) -> Result<ReadDir<'_>, Error> {
        Err(Error::InvalidPath(path.into()))
    }
    fn create_dir_all(&self, path: &str) -> Result<(), Error> {
        Err(Error::InvalidPath(path.into()))
    }
    fn create(&self, path: &str) -> Result<Arc<dyn StorageFile>, Error> {
        Err(Error::InvalidPath(path.into()))
    }
    fn remove(&self, path: &str) -> Result<(), Error> {
        Err(Error::InvalidPath(path.into()))
    }
    fn install_file<'a>(
        &'a self,
        _: Box<dyn tokio::io::AsyncRead + Send + Unpin>,
        _: &str,
    ) -> BoxFuture<'a, Result<InstallResult, Error>> {
        Box::pin(async { Err(Error::Unsupported("fixed card image".into())) })
    }
}

impl MountableStorage for CardStorage {
    fn rename(&self, path: &str, _: &str) -> Result<(), Error> {
        Err(Error::InvalidPath(path.into()))
    }
    fn truncate(&self, _: &str, _: u64) -> Result<(), Error> {
        Err(Error::Unsupported("fixed card capacity".into()))
    }
    fn sync(&self, path: &str) -> Result<(), Error> {
        self.open(path, false)?.sync()
    }
}

struct CardFile {
    storage: CardStorage,
    write: bool,
}

impl CardFile {
    fn with_image<T>(
        &self,
        op: impl FnOnce(&mut RawImage) -> std::io::Result<T>,
    ) -> Result<T, Error> {
        let mut guard = self.storage.image.lock();
        let SessionImage::Mounted(image) = &mut *guard else {
            return Err(Error::Unsupported("SD session finalized".into()));
        };
        op(image).map_err(|source| Error::io(std::path::Path::new("sd.raw"), source))
    }
}

impl StorageFile for CardFile {
    fn metadata(&self) -> Result<Metadata, Error> {
        self.storage.metadata("")
    }
    fn read_at(&self, offset: u64, bytes: &mut [u8]) -> Result<usize, Error> {
        let len = self
            .storage
            .metadata
            .len
            .saturating_sub(offset)
            .min(bytes.len() as u64) as usize;
        if len == 0 {
            return Ok(0);
        }
        self.with_image(|file| {
            file.seek(SeekFrom::Start(offset))?;
            file.read_exact(&mut bytes[..len])?;
            Ok(len)
        })
    }
    fn write_at(&self, offset: u64, bytes: &[u8]) -> Result<usize, Error> {
        if !self.write || offset.saturating_add(bytes.len() as u64) > self.storage.metadata.len {
            return Err(Error::Unsupported("invalid SD card write".into()));
        }
        self.with_image(|file| {
            file.seek(SeekFrom::Start(offset))?;
            file.write(bytes)
        })
    }
    fn set_len(&self, len: u64) -> Result<(), Error> {
        self.storage.truncate("", len)
    }
    fn flush(&self) -> Result<(), Error> {
        self.with_image(Write::flush)
    }
    fn sync(&self) -> Result<(), Error> {
        self.with_image(|file| file.sync_all())
    }
}
