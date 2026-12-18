use std::borrow::Cow;
use std::fmt;

use zerocopy::{
    FromBytes, Immutable, IntoBytes, KnownLayout, Unaligned, byteorder::big_endian::U16,
};

use super::ecc::{BLOCK_SIZE, BlockCode, PAYLOAD_SIZE};
use crate::impls::memorycard::{CardBytes, NAME_SIZE, RawMemoryCardImage};

pub(crate) const RAW_SIZE: usize = 8 * 1024;
const BLOCKS: usize = RAW_SIZE / BLOCK_SIZE;
pub(crate) const DATA_BLOCKS: usize = BLOCKS - 3;
const FOOTER: usize = RAW_SIZE - BLOCK_SIZE;
const FREE_BLOCKS: usize = FOOTER + 0x10;
const FILE_COUNT: usize = FOOTER + 0x18;
const ENTRY_SIZE: usize = size_of::<Entry>();
const FOOTER_TEMPLATE: [u8; BLOCK_SIZE] = *b"___________\0\0\0\0\x40\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0SEGA_CD_ROM\0\x01\0\0\0RAM_CARTRIDGE___";

#[derive(Clone, Copy, Debug, Default, FromBytes, IntoBytes, KnownLayout, Immutable, Unaligned)]
#[repr(C)]
pub(crate) struct Entry {
    pub(crate) name: [u8; NAME_SIZE],
    ecc: u8,
    start: U16,
    size: U16,
}

const _: () = assert!(ENTRY_SIZE == 16);

impl Entry {
    pub(crate) fn title(&self) -> String {
        String::from_utf8_lossy(&self.name)
            .trim_end_matches(['_', '\0'])
            .to_owned()
    }
}

pub(crate) struct Save<'a> {
    entry: Entry,
    data: Cow<'a, [u8]>,
}

impl<'a> Save<'a> {
    pub(crate) fn from_canonical(bytes: &'a [u8]) -> Result<Self, ParseError> {
        let (entry, data) = Entry::read_from_prefix(bytes)
            .map_err(|_| ParseError::Malformed("save is shorter than its directory entry"))?;
        if data.is_empty() || data.len() != usize::from(entry.size.get()) * BLOCK_SIZE {
            return Err(ParseError::Malformed(
                "save data does not match its block count",
            ));
        }
        Ok(Self {
            entry,
            data: Cow::Borrowed(data),
        })
    }

    pub(crate) fn entry(&self) -> &Entry {
        &self.entry
    }

    pub(crate) fn blocks(&self) -> usize {
        usize::from(self.entry.size.get())
    }

    pub(crate) fn canonical(&self) -> Vec<u8> {
        let entry = Entry {
            start: U16::new(0),
            ..self.entry
        };
        let mut bytes = entry.as_bytes().to_vec();
        bytes.extend_from_slice(&self.data);
        bytes
    }
}

type DecodedEntry = (Entry, Result<Save<'static>, ParseError>);

pub(crate) struct BackupRam<'a> {
    bytes: CardBytes<'a>,
    entries: Vec<Entry>,
    next_block: usize,
}

impl BackupRam<'_> {
    fn repeated(bytes: &[u8], offset: usize) -> Option<u16> {
        let codes = <[U16; 4]>::read_from_bytes(&bytes[offset..offset + 8]).ok()?;
        codes[..2]
            .iter()
            .find(|code| codes.iter().filter(|other| *other == *code).count() >= 3)
            .map(|code| code.get())
    }

    fn set_repeated(bytes: &mut [u8], offset: usize, value: u16) {
        for chunk in bytes[offset..offset + 8].as_chunks_mut::<2>().0 {
            chunk.copy_from_slice(&value.to_be_bytes());
        }
    }

    fn entry_block(index: usize) -> usize {
        FOOTER - BLOCK_SIZE * (index / 2 + 1)
    }

    fn entry(bytes: &[u8], index: usize) -> Result<Entry, ParseError> {
        let block = Self::entry_block(index);
        let payload = BlockCode::decode(&bytes[block..block + BLOCK_SIZE])
            .ok_or(ParseError::Malformed("directory entry fails its checksum"))?;
        let half = if index.is_multiple_of(2) {
            ENTRY_SIZE
        } else {
            0
        };
        Ok(
            Entry::read_from_bytes(&payload[half..half + ENTRY_SIZE])
                .expect("an entry is 16 bytes"),
        )
    }

    fn data(bytes: &[u8], entry: &Entry, directory: usize) -> Result<Save<'static>, ParseError> {
        let start = usize::from(entry.start.get());
        let end = start + usize::from(entry.size.get());
        if start == 0 || end > directory {
            return Err(ParseError::Malformed("file lies outside the data area"));
        }
        Ok(Save {
            entry: *entry,
            data: Cow::Owned(bytes[start * BLOCK_SIZE..end * BLOCK_SIZE].to_vec()),
        })
    }

    fn decode(&self) -> Result<Vec<DecodedEntry>, ParseError> {
        let bytes = self.bytes.as_slice();
        let count = usize::from(
            Self::repeated(bytes, FILE_COUNT)
                .ok_or(ParseError::Malformed("file count is unreadable"))?,
        );
        if count > (DATA_BLOCKS - 1) * 2 {
            return Err(ParseError::Malformed("file count exceeds the directory"));
        }
        let directory = Self::entry_block(count) / BLOCK_SIZE;
        (0..count)
            .map(|index| {
                let entry = Self::entry(bytes, index)?;
                Ok((entry, Self::data(bytes, &entry, directory)))
            })
            .collect()
    }

    fn write_directory(&mut self) -> Result<(), ParseError> {
        let count = self.entries.len();
        let used = self.next_block - 1 + count / 2 + 1;
        let bytes = self.bytes.as_mut_slice().ok_or(ParseError::ReadOnly)?;
        let index = count - 1;
        let pair = index - index % 2;
        let mut payload = [0; PAYLOAD_SIZE];
        payload[ENTRY_SIZE..].copy_from_slice(self.entries[pair].as_bytes());
        if let Some(entry) = self.entries.get(pair + 1) {
            payload[..ENTRY_SIZE].copy_from_slice(entry.as_bytes());
        }
        let block = Self::entry_block(index);
        bytes[block..block + BLOCK_SIZE].copy_from_slice(&BlockCode::encode(&payload));
        Self::set_repeated(bytes, FREE_BLOCKS, (BLOCKS - 2 - used) as u16);
        Self::set_repeated(bytes, FILE_COUNT, count as u16);
        Ok(())
    }
}

impl<'a> RawMemoryCardImage<'a> for BackupRam<'a> {
    type Error = ParseError;
    type Identity = [u8; NAME_SIZE];
    type Save<'card> = Save<'card>;

    const BLOCK_SIZE: u64 = BLOCK_SIZE as u64;
    const MAX_BLOCKS: u32 = DATA_BLOCKS as u32;

    fn empty(blocks: u32) -> Result<Self, Self::Error> {
        if blocks as usize != DATA_BLOCKS {
            return Err(ParseError::InvalidCapacity(blocks));
        }
        let mut bytes = vec![0; RAW_SIZE];
        bytes[FOOTER..].copy_from_slice(&FOOTER_TEMPLATE);
        Self::set_repeated(&mut bytes, FREE_BLOCKS, DATA_BLOCKS as u16);
        Ok(Self {
            bytes: CardBytes::Owned(bytes),
            entries: Vec::new(),
            next_block: 1,
        })
    }

    fn new(bytes: &'a [u8], blocks: u32) -> Result<Self, Self::Error> {
        if blocks as usize != DATA_BLOCKS {
            return Err(ParseError::InvalidCapacity(blocks));
        }
        if bytes.len() != RAW_SIZE {
            return Err(ParseError::InvalidCardSize(bytes.len()));
        }
        if bytes[FOOTER + 0x20..] != FOOTER_TEMPLATE[0x20..] {
            return Err(ParseError::InvalidSignature);
        }
        Ok(Self {
            bytes: CardBytes::Borrowed(bytes),
            entries: Vec::new(),
            next_block: BLOCKS,
        })
    }

    fn into_owned(self) -> Vec<u8> {
        self.bytes.into_owned()
    }

    fn saves(&self) -> Result<Vec<Self::Save<'_>>, Self::Error> {
        self.decode()?.into_iter().map(|(_, save)| save).collect()
    }

    fn lenient_saves(&self) -> Result<Vec<(Self::Identity, Option<Self::Save<'_>>)>, Self::Error> {
        Ok(self
            .decode()?
            .into_iter()
            .map(|(entry, save)| (entry.name, save.ok()))
            .collect())
    }

    fn append_save(&mut self, save: Self::Save<'_>) -> Result<(), Self::Error> {
        let start = self.next_block;
        let count = self.entries.len() + 1;
        if start - 1 + save.blocks() + count / 2 + 1 > BLOCKS - 2 {
            return Err(ParseError::Full);
        }
        let bytes = self.bytes.as_mut_slice().ok_or(ParseError::ReadOnly)?;
        bytes[start * BLOCK_SIZE..start * BLOCK_SIZE + save.data.len()].copy_from_slice(&save.data);
        self.entries.push(Entry {
            start: U16::new(start as u16),
            ..save.entry
        });
        self.next_block += save.blocks();
        self.write_directory()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ParseError {
    InvalidCapacity(u32),
    InvalidCardSize(usize),
    InvalidSignature,
    Malformed(&'static str),
    ReadOnly,
    Full,
}

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCapacity(blocks) => write!(
                formatter,
                "Mega CD backup RAM holds {DATA_BLOCKS} blocks, not {blocks}"
            ),
            Self::InvalidCardSize(size) => {
                write!(formatter, "raw image is {size} bytes instead of {RAW_SIZE}")
            }
            Self::InvalidSignature => formatter.write_str("backup RAM is not formatted"),
            Self::Malformed(reason) => formatter.write_str(reason),
            Self::ReadOnly => formatter.write_str("backup RAM view is read-only"),
            Self::Full => formatter.write_str("backup RAM is full"),
        }
    }
}
