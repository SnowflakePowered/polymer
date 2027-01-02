use super::{Edit, Error, Records};
use crate::{Image, PatchFormat};
use std::{
    collections::BTreeMap,
    io::{self, Read, Seek, SeekFrom},
    sync::{Arc, Mutex},
};

trait Source: Read + Seek + Send {}
impl<T: Read + Seek + Send> Source for T {}

pub struct PatchOverlay {
    source: Mutex<Box<dyn Source>>,
    base_size: u64,
    layers: Vec<Layer>,
}

struct Layer {
    size: u64,
    spans: BTreeMap<u64, Span>,
}

struct Span {
    edit: Arc<Edit>,
    start: usize,
    end: u64,
}

impl From<io::Error> for Error {
    fn from(value: io::Error) -> Self {
        Self::Invalid(value.to_string())
    }
}

impl PatchOverlay {
    pub fn open<F: PatchFormat + ?Sized>(
        path: &std::path::Path,
        patches: Vec<Box<F>>,
    ) -> Result<Self, Error> {
        let mut options = std::fs::File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1);
        }
        Self::from_reader(options.open(path)?, patches)
    }

    pub fn from_reader<F: PatchFormat + ?Sized>(
        mut source: impl Read + Seek + Send + 'static,
        patches: Vec<Box<F>>,
    ) -> Result<Self, Error> {
        let base_size = source.seek(SeekFrom::End(0))?;
        let mut overlay = Self {
            source: Mutex::new(Box::new(source)),
            base_size,
            layers: vec![],
        };
        for patch in patches {
            overlay.push(patch)?;
        }
        Ok(overlay)
    }

    pub fn size(&self) -> u64 {
        self.layers.last().map_or(self.base_size, |l| l.size)
    }

    pub fn push<F: PatchFormat + ?Sized>(&mut self, patch: Box<F>) -> Result<(), Error> {
        if self.layers.len() >= 64 {
            return Err(Error::Limit("patch chain"));
        }
        self.verify(patch.source())?;
        let target = patch.target();
        let records = patch.into_records()?;
        self.check_source(&records)?;
        let size = records.target.map_or(self.size(), |n| n as u64);
        let mut layer = Layer {
            size,
            spans: BTreeMap::new(),
        };
        for (offset, edit) in records.edits {
            let offset = offset as u64;
            let end = offset + edit.len() as u64;
            if records.target.is_none() {
                layer.size = layer.size.max(end);
            }
            self.check_edit(offset, &edit)?;
            if offset < layer.size {
                layer.insert(offset, edit)?;
            }
        }
        if layer.size > crate::Format::MAX_IMAGE_BYTES {
            return Err(Error::Limit("image size"));
        }
        self.layers.push(layer);
        let result = self
            .verify(target)
            .and_then(|_| self.check_windows(records.windows));
        if result.is_err() {
            self.layers.pop();
        }
        result
    }

    fn check_source(&self, records: &Records) -> Result<(), Error> {
        if records
            .source
            .is_some_and(|size| size as u64 != self.size())
        {
            return Err(Error::Invalid("patch source size mismatch".into()));
        }
        for (offset, check) in &records.checks {
            let mut buf = vec![0; check.len()];
            if self.read_at(*offset as u64, &mut buf)? != buf.len() || &buf != check {
                return Err(Error::Invalid("patch block check failed".into()));
            }
        }
        Ok(())
    }

    fn check_edit(&self, offset: u64, edit: &Edit) -> Result<(), Error> {
        match edit {
            Edit::Source(at, len)
                if at.checked_add(*len as u64).is_none_or(|n| n > self.size()) =>
            {
                Err(Error::Invalid("copy outside source".into()))
            }
            Edit::Target(at, _) if *at >= offset => {
                Err(Error::Invalid("forward target copy".into()))
            }
            Edit::Xor(mask, Some((before, after))) => {
                let mut block = vec![0; mask.len()];
                self.read_at(offset, &mut block)?;
                Records::xor(&mut block, mask, *before, *after)
            }
            _ => Ok(()),
        }
    }

    fn verify(&self, image: Option<Image>) -> Result<(), Error> {
        if let Some(image) = image {
            if self.size() != image.size as u64 {
                return Err(Error::Invalid("image size mismatch".into()));
            }
            let mut crc = crc32fast::Hasher::new();
            self.visit(0, self.size(), |chunk| crc.update(chunk))?;
            if crc.finalize() != image.crc32 {
                return Err(Error::Invalid("image CRC mismatch".into()));
            }
        }
        Ok(())
    }

    fn check_windows(&self, windows: Vec<(u64, u64, u32)>) -> Result<(), Error> {
        for (start, len, expected) in windows {
            let mut adler = adler2::Adler32::new();
            self.visit(start, len, |chunk| adler.write_slice(chunk))?;
            if adler.checksum() != expected {
                return Err(Error::Invalid("window checksum mismatch".into()));
            }
        }
        Ok(())
    }

    pub fn visit(
        &self,
        mut offset: u64,
        len: u64,
        mut consume: impl FnMut(&[u8]),
    ) -> io::Result<()> {
        let end = offset
            .checked_add(len)
            .filter(|n| *n <= self.size())
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        let mut buffer = vec![0; len.min(256 * 1024) as usize];
        while offset < end {
            let n = (end - offset).min(buffer.len() as u64) as usize;
            self.read_at(offset, &mut buffer[..n])?;
            consume(&buffer[..n]);
            offset += n as u64;
        }
        Ok(())
    }

    pub fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.size().saturating_sub(offset).min(buf.len() as u64) as usize;
        if n != 0 {
            let mut source = self
                .source
                .lock()
                .map_err(|_| io::Error::other("patch source poisoned"))?;
            Layer::read(
                &self.layers,
                &mut **source,
                self.base_size,
                offset,
                &mut buf[..n],
            )?;
        }
        Ok(n)
    }
}

impl Layer {
    fn insert(&mut self, offset: u64, edit: Edit) -> Result<(), Error> {
        let end = offset + edit.len() as u64;
        let first = self
            .spans
            .range(..=offset)
            .next_back()
            .filter(|(_, span)| span.end > offset)
            .map_or(offset, |(&start, _)| start);
        let replaced = self
            .spans
            .range(first..end)
            .map(|(&n, _)| n)
            .collect::<Vec<_>>();
        for start in replaced {
            let old = self.spans.remove(&start).unwrap();
            if start < offset {
                self.spans.insert(
                    start,
                    Span {
                        edit: old.edit.clone(),
                        start: old.start,
                        end: offset,
                    },
                );
            }
            if old.end > end {
                self.spans.insert(
                    end,
                    Span {
                        edit: old.edit,
                        start: old.start + (end - start) as usize,
                        end: old.end,
                    },
                );
            }
        }
        self.spans.insert(
            offset,
            Span {
                edit: Arc::new(edit),
                start: 0,
                end,
            },
        );
        Ok(())
    }

    fn read(
        layers: &[Self],
        source: &mut dyn Source,
        base: u64,
        mut offset: u64,
        mut buf: &mut [u8],
    ) -> io::Result<()> {
        let Some((layer, prior)) = layers.split_last() else {
            let n = base.saturating_sub(offset).min(buf.len() as u64) as usize;
            if n > 0 {
                source.seek(SeekFrom::Start(offset))?;
                source.read_exact(&mut buf[..n])?;
            }
            buf[n..].fill(0);
            return Ok(());
        };
        while !buf.is_empty() {
            if offset >= layer.size {
                buf.fill(0);
                break;
            }
            let mut n = layer.piece(prior, source, base, offset, buf)?;
            if let Some((&start, span)) = layer.spans.range(..=offset).next_back()
                && let Edit::Target(at, _) = span.edit.as_ref()
                && offset < span.end
            {
                let period = (start - at) as usize;
                let end = buf.len().min((span.end - offset) as usize);
                if end > period {
                    while n < period {
                        n += layer.piece(
                            prior,
                            source,
                            base,
                            offset + n as u64,
                            &mut buf[n..period],
                        )?;
                    }
                    while n < end {
                        let count = n.min(end - n);
                        buf.copy_within(..count, n);
                        n += count;
                    }
                }
            }
            offset += n as u64;
            buf = &mut buf[n..];
        }
        Ok(())
    }

    fn piece(
        &self,
        prior: &[Self],
        source: &mut dyn Source,
        base: u64,
        mut offset: u64,
        buf: &mut [u8],
    ) -> io::Result<usize> {
        let mut len = (self.size - offset).min(buf.len() as u64);
        loop {
            let Some((&start, span)) = self
                .spans
                .range(..=offset)
                .next_back()
                .filter(|(_, s)| offset < s.end)
            else {
                if let Some((&next, _)) = self.spans.range(offset..).next() {
                    len = len.min(next - offset);
                }
                Self::read(prior, source, base, offset, &mut buf[..len as usize])?;
                return Ok(len as usize);
            };
            len = len.min(span.end - offset);
            let index = span.start + (offset - start) as usize;
            let dest = &mut buf[..len as usize];
            match span.edit.as_ref() {
                Edit::Target(at, _) => {
                    let period = start - at;
                    offset = at + (index as u64 % period);
                    len = len.min(start - offset);
                    continue;
                }
                Edit::Source(at, _) => Self::read(prior, source, base, at + index as u64, dest)?,
                Edit::Xor(mask, _) => {
                    Self::read(prior, source, base, offset, dest)?;
                    for (byte, x) in dest.iter_mut().zip(&mask[index..]) {
                        *byte ^= x;
                    }
                }
                Edit::Bytes(bytes) => dest.copy_from_slice(&bytes[index..index + dest.len()]),
                Edit::Fill(_, value) => dest.fill(*value),
            }
            return Ok(len as usize);
        }
    }
}
