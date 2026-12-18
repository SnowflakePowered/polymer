use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt;

use zerocopy::{
    FromBytes, Immutable, IntoBytes, KnownLayout, Unaligned,
    byteorder::big_endian::{U16, U32},
};

use crate::impls::memorycard::{CardBytes, NAME_SIZE, RawMemoryCardImage};

pub(crate) const BLOCK_SIZE: usize = 64;
pub(crate) const BLOCKS: usize = 512;
pub(crate) const DATA_BLOCKS: usize = BLOCKS - 2;
pub(crate) const RAW_SIZE: usize = BLOCK_SIZE * BLOCKS;

const SIGNATURE: &[u8; 16] = b"BackUpRam Format";
const HEADER_SIZE: usize = size_of::<FileHeader>();
const BLOCK_PAYLOAD: usize = BLOCK_SIZE - 4;
const IN_USE: [u8; 4] = [0x80, 0, 0, 0];

#[derive(Clone, Copy, Debug, FromBytes, IntoBytes, KnownLayout, Immutable, Unaligned)]
#[repr(C)]
pub(crate) struct FileHeader {
    pub(crate) name: [u8; NAME_SIZE],
    language: u8,
    pub(crate) comment: [u8; 10],
    date: U32,
    size: U32,
}

const _: () = assert!(HEADER_SIZE == 30);

impl FileHeader {
    pub(crate) fn comment(&self) -> String {
        Self::text(&self.comment)
    }

    pub(crate) fn text(bytes: &[u8]) -> String {
        let end = bytes
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(bytes.len());
        String::from_utf8_lossy(&bytes[..end]).trim().to_owned()
    }
}

pub(crate) struct Save<'a> {
    header: FileHeader,
    data: Cow<'a, [u8]>,
}

impl<'a> Save<'a> {
    pub(crate) fn from_canonical(bytes: &'a [u8]) -> Result<Self, ParseError> {
        let (header, data) = FileHeader::read_from_prefix(bytes)
            .map_err(|_| ParseError::Malformed("save is shorter than its header"))?;
        if data.len() != header.size.get() as usize {
            return Err(ParseError::Malformed("save size does not match its header"));
        }
        Ok(Self {
            header,
            data: Cow::Borrowed(data),
        })
    }

    pub(crate) fn header(&self) -> &FileHeader {
        &self.header
    }

    pub(crate) fn blocks(&self) -> usize {
        (HEADER_SIZE + self.data.len()).div_ceil(BLOCK_PAYLOAD - 2)
    }

    pub(crate) fn canonical(&self) -> Vec<u8> {
        let mut bytes = self.header.as_bytes().to_vec();
        bytes.extend_from_slice(&self.data);
        bytes
    }
}

type DecodedFile = (FileHeader, Result<Save<'static>, ParseError>);

pub(crate) struct BackupRam<'a> {
    bytes: CardBytes<'a>,
    next_block: usize,
}

impl BackupRam<'_> {
    fn stream_offset(blocks: &[usize], position: usize) -> Option<usize> {
        let block = *blocks.get(position / BLOCK_PAYLOAD)?;
        Some(block * BLOCK_SIZE + 4 + position % BLOCK_PAYLOAD)
    }

    fn block_list(bytes: &[u8], first: usize) -> Result<Vec<usize>, ParseError> {
        let mut blocks = vec![first];
        let mut seen = HashSet::from([first]);
        let mut position = HEADER_SIZE;
        loop {
            let offset = Self::stream_offset(&blocks, position)
                .ok_or(ParseError::Malformed("block list runs past its blocks"))?;
            let (next, _) = U16::read_from_prefix(&bytes[offset..])
                .map_err(|_| ParseError::Malformed("block list runs past the card"))?;
            let next = usize::from(next.get());
            if next == 0 {
                return Ok(blocks);
            }
            if !(2..BLOCKS).contains(&next) || !seen.insert(next) {
                return Err(ParseError::Malformed("block list names an invalid block"));
            }
            blocks.push(next);
            position += 2;
        }
    }

    fn file(bytes: &[u8], first: usize) -> Result<Save<'static>, ParseError> {
        let start = first * BLOCK_SIZE + 4;
        let header = FileHeader::read_from_bytes(&bytes[start..start + HEADER_SIZE])
            .expect("a header fits in a block");
        let blocks = Self::block_list(bytes, first)?;
        let start = HEADER_SIZE + blocks.len() * 2;
        let size = header.size.get() as usize;
        if start + size > blocks.len() * BLOCK_PAYLOAD {
            return Err(ParseError::Malformed("file is larger than its blocks"));
        }
        let data = (start..start + size)
            .map(|position| bytes[Self::stream_offset(&blocks, position).expect("checked above")])
            .collect::<Vec<_>>();
        Ok(Save {
            header,
            data: Cow::Owned(data),
        })
    }

    fn decode(&self) -> Result<Vec<DecodedFile>, ParseError> {
        let bytes = self.bytes.as_slice();
        Ok((2..BLOCKS)
            .filter(|block| bytes[block * BLOCK_SIZE..block * BLOCK_SIZE + 4] == IN_USE)
            .map(|block| {
                let start = block * BLOCK_SIZE + 4;
                let header = FileHeader::read_from_bytes(&bytes[start..start + HEADER_SIZE])
                    .expect("a header fits in a block");
                (header, Self::file(bytes, block))
            })
            .collect())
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
        for chunk in bytes[..BLOCK_SIZE].as_chunks_mut::<{ SIGNATURE.len() }>().0 {
            chunk.copy_from_slice(SIGNATURE);
        }
        Ok(Self {
            bytes: CardBytes::Owned(bytes),
            next_block: 2,
        })
    }

    fn new(bytes: &'a [u8], blocks: u32) -> Result<Self, Self::Error> {
        if blocks as usize != DATA_BLOCKS {
            return Err(ParseError::InvalidCapacity(blocks));
        }
        if bytes.len() != RAW_SIZE {
            return Err(ParseError::InvalidCardSize(bytes.len()));
        }
        if bytes[..BLOCK_SIZE]
            .as_chunks::<{ SIGNATURE.len() }>()
            .0
            .iter()
            .any(|chunk| chunk != SIGNATURE)
        {
            return Err(ParseError::InvalidSignature);
        }
        Ok(Self {
            bytes: CardBytes::Borrowed(bytes),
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
            .map(|(header, save)| (header.name, save.ok()))
            .collect())
    }

    fn append_save(&mut self, save: Self::Save<'_>) -> Result<(), Self::Error> {
        let count = save.blocks();
        let first = self.next_block;
        if first + count > BLOCKS {
            return Err(ParseError::Full);
        }
        let mut stream = save.header.as_bytes().to_vec();
        for block in first + 1..first + count {
            stream.extend_from_slice(&(block as u16).to_be_bytes());
        }
        stream.extend_from_slice(&[0, 0]);
        stream.extend_from_slice(&save.data);
        stream.resize(count * BLOCK_PAYLOAD, 0);
        let bytes = self.bytes.as_mut_slice().ok_or(ParseError::ReadOnly)?;
        for (index, payload) in stream.as_chunks::<BLOCK_PAYLOAD>().0.iter().enumerate() {
            let offset = (first + index) * BLOCK_SIZE;
            let flag = if index == 0 { IN_USE } else { [0; 4] };
            bytes[offset..offset + 4].copy_from_slice(&flag);
            bytes[offset + 4..offset + BLOCK_SIZE].copy_from_slice(payload);
        }
        self.next_block += count;
        Ok(())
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
                "Saturn backup RAM holds {DATA_BLOCKS} blocks, not {blocks}"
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
