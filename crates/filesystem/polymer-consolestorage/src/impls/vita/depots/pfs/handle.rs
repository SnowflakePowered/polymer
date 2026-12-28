use super::{PfsFile, VitaPfs};
use crate::{Error, Metadata, StorageFile};
use parking_lot::Mutex;
use std::{io, path::Path, sync::Arc};

pub(super) struct PfsHandle {
    source: Arc<dyn StorageFile>,
    image: Arc<VitaPfs>,
    file: PfsFile,
    secret: [u8; 20],
    tweak: [u8; 16],
    sector_size: u64,
    cache: Mutex<Option<(u32, Arc<Vec<u8>>)>>,
}

impl PfsHandle {
    pub fn open(
        source: Arc<dyn StorageFile>,
        image: &Arc<VitaPfs>,
        file: &PfsFile,
    ) -> Result<Arc<dyn StorageFile>, Error> {
        if source.metadata()?.len < file.size {
            return Err(Error::malformed(&file.path, "truncated PFS file"));
        }
        let (sector_size, tweak) = if file.protected() && file.size != 0 {
            let table = image
                .unicv
                .table_for(file)
                .map_err(|e| Error::io(Path::new(&file.path), e))?;
            (
                u64::from(table.sector_size),
                image.cipher.tweak(table, file.table),
            )
        } else {
            (0, [0; 16])
        };
        Ok(Arc::new(Self {
            source,
            image: image.clone(),
            file: file.clone(),
            secret: image.cipher.secret(file.table),
            tweak,
            sector_size,
            cache: Mutex::new(None),
        }))
    }

    fn sector(&self, index: u32) -> Result<Arc<Vec<u8>>, Error> {
        if let Some((_, data)) = self
            .cache
            .lock()
            .as_ref()
            .filter(|(cached, _)| *cached == index)
        {
            return Ok(data.clone());
        }
        let offset = u64::from(index) * self.sector_size;
        let len = (self.file.size - offset).min(self.sector_size) as usize;
        let mut data = Arc::new(vec![0; len]);
        let buffer = Arc::get_mut(&mut data).unwrap();
        let mut read = 0;
        while read < len {
            let count = self
                .source
                .read_at(offset + read as u64, &mut buffer[read..])?;
            if count == 0 {
                return Err(Error::io(
                    Path::new(&self.file.path),
                    io::ErrorKind::UnexpectedEof.into(),
                ));
            }
            read += count;
        }
        if self.file.signed {
            let table = self
                .image
                .unicv
                .table_for(&self.file)
                .map_err(|e| Error::io(Path::new(&self.file.path), e))?;
            let signature = self
                .image
                .unicv
                .signature(self.file.table, table, index)
                .map_err(|e| Error::io(Path::new(&self.file.path), e))?;
            if !super::PfsCipher::verify(&self.secret, index, buffer, signature) {
                return Err(Error::IntegrityMatchFailed {
                    failed: format!("{} sector {index}", self.file.path),
                });
            }
        }
        if self.file.encrypted {
            self.image.cipher.decrypt(&self.tweak, offset, buffer);
        }
        *self.cache.lock() = Some((index, data.clone()));
        Ok(data)
    }
}

impl StorageFile for PfsHandle {
    fn metadata(&self) -> Result<Metadata, Error> {
        Ok(Metadata {
            len: self.file.size,
            ..self.source.metadata()?
        })
    }

    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<usize, Error> {
        let len = self
            .file
            .size
            .saturating_sub(offset)
            .min(buffer.len() as u64) as usize;
        if len == 0 {
            return Ok(0);
        }
        if self.sector_size == 0 {
            return self.source.read_at(offset, &mut buffer[..len]);
        }
        let mut copied = 0;
        while copied < len {
            let position = offset + copied as u64;
            let sector = self.sector((position / self.sector_size) as u32)?;
            let start = (position % self.sector_size) as usize;
            let count = (len - copied).min(sector.len() - start);
            buffer[copied..copied + count].copy_from_slice(&sector[start..start + count]);
            copied += count;
        }
        Ok(copied)
    }

    fn write_at(&self, _: u64, _: &[u8]) -> Result<usize, Error> {
        Err(super::PfsOverlay::denied(&self.file.path))
    }
    fn set_len(&self, _: u64) -> Result<(), Error> {
        Err(super::PfsOverlay::denied(&self.file.path))
    }
    fn flush(&self) -> Result<(), Error> {
        Ok(())
    }
    fn sync(&self) -> Result<(), Error> {
        Ok(())
    }
}
