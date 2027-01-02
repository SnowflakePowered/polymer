use std::{
    fs::File,
    io::{BufReader, Read},
    path::Path,
};

use crate::{Entry, Error, Format, Sink, Unarchiver};

pub(crate) struct ZipUnarchiver(zip::ZipArchive<BufReader<File>>);

impl ZipUnarchiver {
    pub(crate) fn open(path: &Path) -> Result<Self, Error> {
        zip::ZipArchive::new(BufReader::new(File::open(path)?))
            .map(Self)
            .map_err(|error| Error::invalid(Format::Zip, error))
    }
}

impl Unarchiver for ZipUnarchiver {
    fn entries(&mut self) -> Result<Vec<Entry>, Error> {
        let mut entries = Vec::new();
        for index in 0..self.0.len() {
            let file = self
                .0
                .by_index_raw(index)
                .map_err(|error| Error::invalid(Format::Zip, error))?;
            if !file.is_dir() {
                entries.push(Entry {
                    path: file
                        .name()
                        .map_err(|error| Error::invalid(Format::Zip, error))?
                        .into_owned(),
                    size: file.size(),
                });
            }
        }
        Ok(entries)
    }

    fn extract(&mut self, sink: &mut Sink<'_>) -> Result<(), Error> {
        for index in 0..self.0.len() {
            let mut file = self
                .0
                .by_index(index)
                .map_err(|error| Error::invalid(Format::Zip, error))?;
            if file.is_dir() {
                continue;
            }
            let name = file
                .name()
                .map_err(|error| Error::invalid(Format::Zip, error))?
                .into_owned();
            if file.is_symlink() {
                let mut target = String::new();
                file.read_to_string(&mut target)?;
                sink.symlink(&name, &target)?;
                continue;
            }
            let mode = file.unix_mode();
            sink.file(&name, mode, |output| Ok(std::io::copy(&mut file, output)?))?;
        }
        Ok(())
    }
}

pub struct ZipReader(ZipUnarchiver);

pub struct ZipEntry {
    pub path: String,
    pub size: u64,
    pub crc32: u32,
    index: usize,
}

impl ZipReader {
    pub fn open(path: &Path, max_entries: usize) -> Result<Self, Error> {
        let archive = ZipUnarchiver::open(path)?;
        if archive.0.len() > max_entries {
            return Err(Error::invalid(Format::Zip, "too many archive members"));
        }
        Ok(Self(archive))
    }

    pub fn files(&mut self) -> Result<Vec<ZipEntry>, Error> {
        let mut files = Vec::new();
        let archive = &mut self.0.0;
        for index in 0..archive.len() {
            let file = archive
                .by_index_raw(index)
                .map_err(|e| Error::invalid(Format::Zip, e))?;
            if file.is_dir() {
                continue;
            }
            let path = file
                .name()
                .map_err(|e| Error::invalid(Format::Zip, e))?
                .replace('\\', "/");
            if file.is_symlink()
                || file
                    .unix_mode()
                    .is_some_and(|m| !matches!(m & 0o170000, 0 | 0o100000))
                || path.contains(':')
                || path.split('/').any(|p| !crate::Archive::valid_component(p))
            {
                return Err(Error::UnsafePath(path));
            }
            files.push(ZipEntry {
                path,
                index,
                size: file.size(),
                crc32: file.crc32(),
            });
        }
        Ok(files)
    }

    pub fn read(&mut self, entry: &ZipEntry, limit: u64) -> Result<Vec<u8>, Error> {
        let mut bytes = Vec::new();
        self.copy(entry, &mut bytes, limit)?;
        Ok(bytes)
    }

    pub fn copy(
        &mut self,
        entry: &ZipEntry,
        output: &mut impl std::io::Write,
        limit: u64,
    ) -> Result<(), Error> {
        if entry.size > limit {
            return Err(Error::invalid(Format::Zip, "entry exceeds output limit"));
        }
        let file = self
            .0
            .0
            .by_index(entry.index)
            .map_err(|e| Error::invalid(Format::Zip, e))?;
        if file.size() != entry.size || file.crc32() != entry.crc32 || file.is_symlink() {
            return Err(Error::invalid(Format::Zip, "archive entry changed"));
        }
        let length = std::io::copy(&mut file.take(entry.size.saturating_add(1)), output)?;
        if length != entry.size {
            return Err(Error::invalid(Format::Zip, "invalid decoded length"));
        }
        Ok(())
    }
}
