use std::{
    cell::{Cell, RefCell},
    fs::File,
    io::Write,
    path::Path,
    rc::Rc,
};

use rars::{
    Archive, ArchiveReadOptions, ArchiveReader, AttrSource, ExtractedEntryMeta, ExtractedLink,
};

use crate::{Entry, Error, Format, Sink, Unarchiver};

pub(crate) struct RarUnarchiver(Archive);

impl RarUnarchiver {
    pub(crate) fn open(path: &Path) -> Result<Self, Error> {
        ArchiveReader::read_path(path)
            .map(Self)
            .map_err(|error| Error::invalid(Format::Rar, error))
    }
}

/// Counts the bytes written to an extracted file, for progress reported when the next entry opens.
struct Counted {
    file: File,
    written: Rc<Cell<u64>>,
}

impl Write for Counted {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        let written = self.file.write(buffer)?;
        self.written.set(self.written.get() + written as u64);
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

impl Unarchiver for RarUnarchiver {
    fn entries(&mut self) -> Result<Vec<Entry>, Error> {
        Ok(self
            .0
            .members()
            .filter(|member| !member.meta.is_directory)
            .map(|member| Entry {
                path: member.meta.name_lossy(),
                size: if member.meta.is_redirection {
                    0
                } else {
                    member.meta.unpacked_size
                },
            })
            .collect())
    }

    fn extract(&mut self, sink: &mut Sink<'_>) -> Result<(), Error> {
        let sink = RefCell::new(sink);
        let failure = RefCell::new(None);
        let written = Rc::new(Cell::new(0));
        let fail = |error: Error| {
            let message = error.to_string();
            failure.replace(Some(error));
            rars::Error::from(std::io::Error::other(message))
        };
        let result = self.0.extract_with_links(
            ArchiveReadOptions::default(),
            |meta: &ExtractedEntryMeta| -> rars::Result<Box<dyn Write>> {
                let mut sink = sink.borrow_mut();
                sink.advance(written.take());
                if meta.is_directory {
                    return Ok(Box::new(std::io::sink()));
                }
                let mode = (meta.attr_source == AttrSource::Unix).then_some(meta.file_attr as u32);
                match sink.create(&meta.name_lossy(), mode).map_err(&fail)? {
                    Some(file) => Ok(Box::new(Counted {
                        file,
                        written: written.clone(),
                    })),
                    None => Ok(Box::new(std::io::sink())),
                }
            },
            |meta: &ExtractedEntryMeta, link: ExtractedLink<'_>| -> rars::Result<()> {
                let name = meta.name_lossy();
                let ExtractedLink::Symlink { target, .. } = link else {
                    tracing::debug!(%name, "skipping RAR link that is not a Unix symbolic link");
                    return Ok(());
                };
                sink.borrow_mut()
                    .symlink(&name, &String::from_utf8_lossy(target))
                    .map_err(&fail)
            },
        );
        if let Some(error) = failure.take() {
            return Err(error);
        }
        result.map_err(|error| Error::invalid(Format::Rar, error))?;
        sink.borrow_mut().advance(written.take());
        Ok(())
    }
}
