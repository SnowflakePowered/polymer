use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt;

use zerocopy::{
    FromBytes, Immutable, IntoBytes, KnownLayout, Unaligned, byteorder::big_endian::U16,
};

use crate::impls::memorycard::{CardBytes, RawMemoryCardImage};

pub(crate) const PAGE_SIZE: usize = 256;
pub(crate) const PAGES: usize = 128;
pub(crate) const FIRST_DATA_PAGE: usize = 5;
pub(crate) const DATA_PAGES: usize = PAGES - FIRST_DATA_PAGE;
pub(crate) const NOTES: usize = 16;
pub(crate) const RAW_SIZE: usize = PAGE_SIZE * PAGES;
pub(crate) const NATIVE_ID_SIZE: usize = 26;

const INODE_PAGE: usize = 1;
const INODE_BACKUP_PAGE: usize = 2;
const NOTE_TABLE: usize = 3 * PAGE_SIZE;
const ID_BLOCKS: [usize; 4] = [0x20, 0x60, 0x80, 0xc0];
const INODE_END: u16 = 0x0001;
const INODE_FREE: u16 = 0x0003;

#[derive(Clone, Copy, Debug, FromBytes, IntoBytes, KnownLayout, Immutable, Unaligned)]
#[repr(C)]
pub(crate) struct Note {
    pub(crate) game_code: [u8; 4],
    pub(crate) publisher: [u8; 2],
    start: U16,
    status: u8,
    reserved: u8,
    data_sum: U16,
    pub(crate) extension: [u8; 4],
    pub(crate) name: [u8; 16],
}

#[derive(FromBytes, IntoBytes, KnownLayout, Immutable, Unaligned)]
#[repr(C)]
struct IdBlock {
    serial: [u8; 0x18],
    device: U16,
    banks: u8,
    version: u8,
    checksum: U16,
    inverted: U16,
}

const _: () = assert!(size_of::<Note>() == 32);
const _: () = assert!(size_of::<IdBlock>() == 32);

impl Note {
    pub(crate) fn identity(&self) -> [u8; NATIVE_ID_SIZE] {
        let mut identity = [0; NATIVE_ID_SIZE];
        identity[..4].copy_from_slice(&self.game_code);
        identity[4..6].copy_from_slice(&self.publisher);
        identity[6..10].copy_from_slice(&self.extension);
        identity[10..].copy_from_slice(&self.name);
        identity
    }

    fn is_empty(&self) -> bool {
        self.game_code == [0; 4] && self.publisher == [0; 2]
    }

    pub(crate) fn title(&self) -> String {
        let decode = |bytes: &[u8]| {
            bytes
                .iter()
                .take_while(|byte| **byte != 0)
                .map(|byte| match byte {
                    0x0f => ' ',
                    0x10..=0x19 => char::from(b'0' + byte - 0x10),
                    0x1a..=0x33 => char::from(b'A' + byte - 0x1a),
                    0x34..=0x41 => char::from(b"!\"#'*+,-./:=?@"[usize::from(byte - 0x34)]),
                    _ => '?',
                })
                .collect::<String>()
        };
        let name = decode(&self.name).trim().to_owned();
        let extension = decode(&self.extension).trim().to_owned();
        if extension.is_empty() {
            name
        } else {
            format!("{name}.{extension}")
        }
    }
}

pub(crate) struct Save<'a> {
    note: Note,
    data: Cow<'a, [u8]>,
}

impl<'a> Save<'a> {
    pub(crate) fn from_canonical(bytes: &'a [u8]) -> Result<Self, ParseError> {
        let (note, data) = Note::read_from_prefix(bytes)
            .map_err(|_| ParseError::Malformed("save is shorter than its note entry"))?;
        if data.is_empty() || data.len() % PAGE_SIZE != 0 {
            return Err(ParseError::Malformed("save data is not whole pages"));
        }
        if note.is_empty() {
            return Err(ParseError::Malformed("save has no game code"));
        }
        Ok(Self {
            note,
            data: Cow::Borrowed(data),
        })
    }

    pub(crate) fn note(&self) -> &Note {
        &self.note
    }

    pub(crate) fn pages(&self) -> usize {
        self.data.len() / PAGE_SIZE
    }

    pub(crate) fn canonical(&self) -> Vec<u8> {
        let mut note = self.note;
        note.start = U16::new(0);
        let mut bytes = note.as_bytes().to_vec();
        bytes.extend_from_slice(&self.data);
        bytes
    }
}

type DecodedNote<'a> = (Note, Result<Save<'a>, ParseError>);

pub(crate) struct ControllerPak<'a> {
    bytes: CardBytes<'a>,
    next_page: usize,
    next_note: usize,
}

impl<'a> ControllerPak<'a> {
    fn inode(bytes: &[u8], table: usize, page: usize) -> u16 {
        <[U16]>::ref_from_bytes(&bytes[table * PAGE_SIZE..(table + 1) * PAGE_SIZE])
            .map_or(INODE_END, |inodes| inodes[page].get())
    }

    fn inode_checksum(bytes: &[u8], table: usize) -> u8 {
        bytes[table * PAGE_SIZE + 2..(table + 1) * PAGE_SIZE]
            .iter()
            .fold(0u8, |sum, byte| sum.wrapping_add(*byte))
    }

    fn inode_table(bytes: &[u8]) -> Result<usize, ParseError> {
        [INODE_PAGE, INODE_BACKUP_PAGE]
            .into_iter()
            .find(|table| bytes[table * PAGE_SIZE + 1] == Self::inode_checksum(bytes, *table))
            .ok_or(ParseError::InvalidChecksum)
    }

    fn note(bytes: &[u8], index: usize) -> &Note {
        let offset = NOTE_TABLE + index * size_of::<Note>();
        Note::ref_from_bytes(&bytes[offset..offset + size_of::<Note>()])
            .expect("notes are unaligned")
    }

    fn chain(bytes: &[u8], table: usize, start: u16) -> Result<Vec<usize>, ParseError> {
        let mut pages = Vec::new();
        let mut seen = HashSet::new();
        let mut page = start;
        loop {
            let index = usize::from(page);
            if !(FIRST_DATA_PAGE..PAGES).contains(&index) || !seen.insert(index) {
                return Err(ParseError::Malformed("note has an invalid page chain"));
            }
            pages.push(index);
            match Self::inode(bytes, table, index) {
                INODE_END => return Ok(pages),
                INODE_FREE => return Err(ParseError::Malformed("note chain reaches a free page")),
                next => page = next,
            }
        }
    }

    fn decode(&self) -> Result<Vec<DecodedNote<'_>>, ParseError> {
        let bytes = self.bytes.as_slice();
        let table = Self::inode_table(bytes)?;
        Ok((0..NOTES)
            .map(|index| *Self::note(bytes, index))
            .filter(|note| !note.is_empty())
            .map(|note| {
                let save = Self::chain(bytes, table, note.start.get()).map(|pages| Save {
                    note,
                    data: Cow::Owned(
                        pages
                            .iter()
                            .flat_map(|page| &bytes[page * PAGE_SIZE..(page + 1) * PAGE_SIZE])
                            .copied()
                            .collect(),
                    ),
                });
                (note, save)
            })
            .collect())
    }

    fn format_id_block(block: &mut IdBlock) {
        block.serial[0x01] = 0x15;
        block.serial[0x04..0x08].copy_from_slice(&0x0003_1415u32.to_be_bytes());
        block.serial[0x08..0x0c].copy_from_slice(&0x0265_3589u32.to_be_bytes());
        block.device = U16::new(0x0001);
        block.banks = 1;
        let checksum = <[U16]>::ref_from_bytes(&block.as_bytes()[..0x1c]).map_or(0, |words| {
            words
                .iter()
                .fold(0u16, |sum, word| sum.wrapping_add(word.get()))
        });
        block.checksum = U16::new(checksum);
        block.inverted = U16::new(0xfff2u16.wrapping_sub(checksum));
    }

    fn write_inode_tables(bytes: &mut [u8]) {
        let checksum = Self::inode_checksum(bytes, INODE_PAGE);
        bytes[INODE_PAGE * PAGE_SIZE + 1] = checksum;
        bytes.copy_within(
            INODE_PAGE * PAGE_SIZE..(INODE_PAGE + 1) * PAGE_SIZE,
            INODE_BACKUP_PAGE * PAGE_SIZE,
        );
    }

    fn set_inode(bytes: &mut [u8], page: usize, value: u16) {
        if let Ok(inodes) = <[U16]>::mut_from_bytes(
            &mut bytes[INODE_PAGE * PAGE_SIZE..(INODE_PAGE + 1) * PAGE_SIZE],
        ) {
            inodes[page] = U16::new(value);
        }
    }
}

impl<'a> RawMemoryCardImage<'a> for ControllerPak<'a> {
    type Error = ParseError;
    type Identity = [u8; NATIVE_ID_SIZE];
    type Save<'card> = Save<'card>;

    const BLOCK_SIZE: u64 = PAGE_SIZE as u64;
    const MAX_BLOCKS: u32 = DATA_PAGES as u32;

    fn empty(blocks: u32) -> Result<Self, Self::Error> {
        if blocks as usize != DATA_PAGES {
            return Err(ParseError::InvalidCapacity(blocks));
        }
        let mut bytes = vec![0; RAW_SIZE];
        for offset in ID_BLOCKS {
            let block = IdBlock::mut_from_bytes(&mut bytes[offset..offset + 32])
                .expect("ID blocks are unaligned");
            Self::format_id_block(block);
        }
        for page in FIRST_DATA_PAGE..PAGES {
            Self::set_inode(&mut bytes, page, INODE_FREE);
        }
        Self::write_inode_tables(&mut bytes);
        Ok(Self {
            bytes: CardBytes::Owned(bytes),
            next_page: FIRST_DATA_PAGE,
            next_note: 0,
        })
    }

    fn new(bytes: &'a [u8], blocks: u32) -> Result<Self, Self::Error> {
        if blocks as usize != DATA_PAGES {
            return Err(ParseError::InvalidCapacity(blocks));
        }
        if bytes.len() != RAW_SIZE {
            return Err(ParseError::InvalidCardSize(bytes.len()));
        }
        Self::inode_table(bytes)?;
        Ok(Self {
            bytes: CardBytes::Borrowed(bytes),
            next_page: PAGES,
            next_note: NOTES,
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
            .map(|(note, save)| (note.identity(), save.ok()))
            .collect())
    }

    fn append_save(&mut self, save: Self::Save<'_>) -> Result<(), Self::Error> {
        let pages = save.pages();
        if self.next_note >= NOTES || self.next_page + pages > PAGES {
            return Err(ParseError::Full);
        }
        let first = self.next_page;
        let note_index = self.next_note;
        let bytes = self.bytes.as_mut_slice().ok_or(ParseError::ReadOnly)?;
        for (index, chunk) in save.data.as_chunks::<PAGE_SIZE>().0.iter().enumerate() {
            let page = first + index;
            bytes[page * PAGE_SIZE..(page + 1) * PAGE_SIZE].copy_from_slice(chunk);
            let next = if index + 1 == pages {
                INODE_END
            } else {
                (page + 1) as u16
            };
            Self::set_inode(bytes, page, next);
        }
        let mut note = save.note;
        note.start = U16::new(first as u16);
        let offset = NOTE_TABLE + note_index * size_of::<Note>();
        bytes[offset..offset + size_of::<Note>()].copy_from_slice(note.as_bytes());
        Self::write_inode_tables(bytes);
        self.next_page += pages;
        self.next_note += 1;
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ParseError {
    InvalidCapacity(u32),
    InvalidCardSize(usize),
    InvalidChecksum,
    Malformed(&'static str),
    ReadOnly,
    Full,
}

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCapacity(pages) => write!(
                formatter,
                "Controller Paks hold {DATA_PAGES} pages, not {pages}"
            ),
            Self::InvalidCardSize(size) => {
                write!(formatter, "raw image is {size} bytes instead of {RAW_SIZE}")
            }
            Self::InvalidChecksum => {
                formatter.write_str("both inode tables have invalid checksums")
            }
            Self::Malformed(reason) => formatter.write_str(reason),
            Self::ReadOnly => formatter.write_str("Controller Pak view is read-only"),
            Self::Full => formatter.write_str("Controller Pak is full"),
        }
    }
}
