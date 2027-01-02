use crate::{
    DirectoryNode, FileNode, FinalizationReason, Metadata, Node, OpenFile, OpenOptions,
    ResourceLease, StorageCodec, StorageMount, VfsError, VfsResult, Volume,
};
use parking_lot::Mutex;
use polymer_consolestorage::savegame::sdcard::{CardSession, RawImage};
use std::{
    io::{Read, Seek, SeekFrom, Write},
    sync::Arc,
};

impl CardVolume {
    pub(super) fn new(session: Arc<CardSession>) -> Self {
        Self {
            session,
            image: Arc::new(Mutex::new(None)),
        }
    }
}

pub(super) struct CardVolume {
    session: Arc<CardSession>,
    image: Arc<Mutex<Option<RawImage>>>,
}

#[derive(Clone)]
struct RawCard {
    file: Arc<Mutex<Option<RawImage>>>,
    capacity: u64,
}

impl Volume for CardVolume {
    fn root(&self) -> VfsResult<Arc<dyn DirectoryNode>> {
        Err(VfsError::Unsupported("raw SD card".into()))
    }
    fn mount(&self, codec: Option<StorageCodec>) -> VfsResult<StorageMount> {
        if codec.is_some() {
            return Err(VfsError::Unsupported("expected a raw SD card mount".into()));
        }
        let mut image = self.image.lock();
        if image.is_none() {
            *image = Some(self.session.mount()?);
        }
        Ok(StorageMount::Node(Node::File(Arc::new(RawCard {
            file: self.image.clone(),
            capacity: self.session.capacity,
        }))))
    }
}

impl ResourceLease for CardVolume {
    fn finalize(&self, _: FinalizationReason) -> VfsResult<()> {
        let mut image = self.image.lock();
        if let Some(raw) = image.as_ref() {
            raw.sync_all()?;
            *image = None;
        }
        self.session.recover()?;
        Ok(())
    }
}

impl RawCard {
    fn image(&self) -> VfsResult<parking_lot::MappedMutexGuard<'_, RawImage>> {
        parking_lot::MutexGuard::try_map(self.file.lock(), Option::as_mut)
            .map_err(|_| VfsError::Unsupported("SD session finalized".into()))
    }
}

impl FileNode for RawCard {
    fn metadata(&self) -> VfsResult<Metadata> {
        Ok(Metadata::file(self.capacity, false))
    }
    fn open(&self, options: OpenOptions) -> VfsResult<Box<dyn OpenFile>> {
        VfsError::require_writable(!options.truncate)?;
        Ok(Box::new(self.clone()))
    }
}

impl OpenFile for RawCard {
    fn metadata(&self) -> VfsResult<Metadata> {
        FileNode::metadata(self)
    }
    fn read(&self, offset: u64, bytes: &mut [u8]) -> VfsResult<usize> {
        if offset >= self.capacity {
            return Ok(0);
        }
        let mut file = self.image()?;
        file.seek(SeekFrom::Start(offset))?;
        let len = (self.capacity - offset).min(bytes.len() as u64) as usize;
        file.read_exact(&mut bytes[..len])?;
        Ok(len)
    }
    fn write(&self, offset: u64, bytes: &[u8]) -> VfsResult<usize> {
        if offset.saturating_add(bytes.len() as u64) > self.capacity {
            return Err(VfsError::Unsupported("write beyond SD card".into()));
        }
        let mut file = self.image()?;
        file.seek(SeekFrom::Start(offset))?;
        Ok(file.write(bytes)?)
    }
    fn flush(&self) -> VfsResult<()> {
        Ok(self.image()?.flush()?)
    }
    fn sync(&self) -> VfsResult<()> {
        Ok(self.image()?.sync_all()?)
    }
}
