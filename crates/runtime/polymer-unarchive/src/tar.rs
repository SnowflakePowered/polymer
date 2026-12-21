use std::{
    fs::File,
    io::{Read, Seek},
    path::Path,
};

use crate::{Entry, Error, Format, Sink, Unarchiver};

/// A tar stream, plain or compressed with gzip or xz, which is read from the
/// start again for every pass.
pub(crate) struct TarUnarchiver(File);

impl TarUnarchiver {
    pub(crate) fn open(path: &Path) -> Result<Self, Error> {
        Ok(Self(File::open(path)?))
    }

    fn archive(&mut self) -> Result<tar::Archive<Box<dyn Read + '_>>, Error> {
        let mut magic = [0; 6];
        self.0.rewind()?;
        let read = self.0.read(&mut magic)?;
        self.0.rewind()?;
        let stream: Box<dyn Read + '_> = match &magic[..read] {
            [0x1f, 0x8b, ..] => Box::new(flate2::read::MultiGzDecoder::new(&mut self.0)),
            [0xfd, b'7', b'z', b'X', b'Z', 0] => {
                Box::new(lzma_rust2::XzReader::new(&mut self.0, true))
            }
            _ => Box::new(&mut self.0),
        };
        Ok(tar::Archive::new(stream))
    }
}

impl Unarchiver for TarUnarchiver {
    fn entries(&mut self) -> Result<Vec<Entry>, Error> {
        let invalid = |error| Error::invalid(Format::Tar, error);
        let mut archive = self.archive()?;
        let mut entries = Vec::new();
        for entry in archive.entries().map_err(invalid)? {
            let entry = entry.map_err(invalid)?;
            if entry.header().entry_type().is_dir() {
                continue;
            }
            entries.push(Entry {
                path: entry
                    .path()
                    .map_err(invalid)?
                    .to_string_lossy()
                    .into_owned(),
                size: entry.size(),
            });
        }
        Ok(entries)
    }

    fn extract(&mut self, sink: &mut Sink<'_>) -> Result<(), Error> {
        let invalid = |error| Error::invalid(Format::Tar, error);
        let mut archive = self.archive()?;
        for entry in archive.entries().map_err(invalid)? {
            let mut entry = entry.map_err(invalid)?;
            let kind = entry.header().entry_type();
            let mode = entry.header().mode().ok();
            let path = entry
                .path()
                .map_err(invalid)?
                .to_string_lossy()
                .into_owned();
            if kind.is_dir() {
                continue;
            }
            if kind.is_symlink() || kind.is_hard_link() {
                let target = entry.link_name().map_err(invalid)?.ok_or_else(|| {
                    Error::invalid(Format::Tar, format!("link '{path}' has no target"))
                })?;
                sink.symlink(&path, &target.to_string_lossy())?;
                continue;
            }
            sink.file(&path, mode, |output| {
                std::io::copy(&mut entry, output).map_err(Error::from)
            })?;
        }
        Ok(())
    }
}
