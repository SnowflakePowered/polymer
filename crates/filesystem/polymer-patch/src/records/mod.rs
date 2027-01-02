mod overlay;
pub use overlay::PatchOverlay;
mod aps;
mod bps;
mod ppf;
mod vcdiff;
use super::{Error, Format};
use formatkit_patch::ips::{Patch as Ips, RecordData};

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let (head, tail) = self
            .0
            .split_at_checked(n)
            .ok_or_else(|| Error::Invalid("truncated patch".into()))?;
        self.0 = tail;
        Ok(head)
    }
    fn number(&mut self, n: usize) -> Result<usize, Error> {
        let mut bytes = [0; 8];
        bytes[..n].copy_from_slice(self.take(n)?);
        usize::try_from(u64::from_le_bytes(bytes)).map_err(|_| Error::Limit("offset"))
    }
}

enum Edit {
    Bytes(Vec<u8>),
    Fill(usize, u8),
    Xor(Vec<u8>, Option<(u16, u16)>),
    Source(u64, usize),
    Target(u64, usize),
}

impl Edit {
    fn len(&self) -> usize {
        match self {
            Self::Bytes(bytes) | Self::Xor(bytes, ..) => bytes.len(),
            Self::Fill(len, _) | Self::Source(_, len) | Self::Target(_, len) => *len,
        }
    }
}

pub struct Records {
    format: crate::Format,
    source: Option<usize>,
    target: Option<usize>,
    windows: Vec<(u64, u64, u32)>,
    checks: Vec<(usize, Vec<u8>)>,
    edits: Vec<(usize, Edit)>,
}

impl Records {
    fn new(format: crate::Format) -> Self {
        Self {
            format,
            source: None,
            target: None,
            windows: Vec::new(),
            checks: Vec::new(),
            edits: Vec::new(),
        }
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.starts_with(b"PATCH") {
            let ips = Ips::parse_with_record_limit(bytes, Format::MAX_ACTIONS)
                .map_err(|e| Error::Invalid(e.to_string()))?;
            let mut records = Self {
                target: ips.truncate_to.map(|v| v as usize),
                ..Self::new(crate::Format::IPS)
            };
            for record in ips.records {
                let edit = match record.data {
                    RecordData::Literal(data) => Edit::Bytes(data.to_vec()),
                    RecordData::Rle { len, value } => Edit::Fill(len as usize, value),
                };
                records.push(record.offset as usize, edit)?;
            }
            Ok(records)
        } else if bytes.starts_with(b"IPS32") {
            Self::ips32(Reader(&bytes[5..]))
        } else if bytes.starts_with(b"PPF") {
            Self::ppf(Reader(bytes))
        } else if bytes.starts_with(b"APS1") {
            Self::aps(bytes)
        } else {
            Err(Error::Unsupported)
        }
    }

    fn push(&mut self, offset: usize, edit: Edit) -> Result<(), Error> {
        if self.edits.len() >= Format::MAX_ACTIONS {
            return Err(Error::Limit("records"));
        }
        let len = edit.len();
        if len == 0 || offset.checked_add(len).is_none() {
            return Err(Error::Invalid("invalid edit range".into()));
        }
        self.edits.push((offset, edit));
        Ok(())
    }

    fn ips32(mut reader: Reader) -> Result<Self, Error> {
        let mut records = Self::new(crate::Format::IPS32);
        loop {
            let raw = reader.take(4)?;
            if raw == b"EEOF" {
                break;
            }
            let offset = u32::from_be_bytes(raw.try_into().unwrap()) as usize;
            let len = u16::from_be_bytes(reader.take(2)?.try_into().unwrap()) as usize;
            let edit = if len == 0 {
                Edit::Fill(
                    u16::from_be_bytes(reader.take(2)?.try_into().unwrap()) as usize,
                    reader.take(1)?[0],
                )
            } else {
                Edit::Bytes(reader.take(len)?.to_vec())
            };
            records.push(offset, edit)?;
        }
        if !reader.0.is_empty() {
            records.target = Some(u32::from_be_bytes(
                reader
                    .0
                    .try_into()
                    .map_err(|_| Error::Invalid("invalid IPS32 trailer".into()))?,
            ) as usize)
        }
        Ok(records)
    }
}

impl crate::PatchFormat for Records {
    fn format(&self) -> crate::Format {
        self.format
    }
    fn into_records(self: Box<Self>) -> Result<Records, Error> {
        Ok(*self)
    }
}
