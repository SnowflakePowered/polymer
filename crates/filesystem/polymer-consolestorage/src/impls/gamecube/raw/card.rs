use std::collections::HashSet;
use std::mem::offset_of;

use uuid::Uuid;
use zerocopy::byteorder::big_endian::{I16, U16, U64};
use zerocopy::{FromBytes, FromZeros, Immutable, IntoBytes, KnownLayout, Unaligned};

use super::super::gci::{self, GciDirent, Region, Save};
use crate::impls::memorycard::{CardBytes, ClaimCounts, RawMemoryCardImage};

pub const BLOCK_SIZE: usize = gci::BLOCK_SIZE;
pub const MC251_BLOCKS: u16 = 251;
const MAX_BLOCKS: u16 = 4091;
pub(in crate::impls::gamecube) const DIRECTORY_ENTRIES: usize = 127;

#[derive(Clone, PartialEq, Eq, FromBytes, IntoBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct Checksum {
    sum: U16,
    inverse: U16,
}

impl Checksum {
    fn of(data: &[u8]) -> Self {
        debug_assert_eq!(data.len() % 2, 0);
        let mut sum = 0u16;
        let mut inverse = 0u16;
        for word in data.as_chunks::<2>().0 {
            let word = u16::from_be_bytes([word[0], word[1]]);
            sum = sum.wrapping_add(word);
            inverse = inverse.wrapping_add(!word);
        }
        Self {
            sum: U16::new(if sum == 0xffff { 0 } else { sum }),
            inverse: U16::new(if inverse == 0xffff { 0 } else { inverse }),
        }
    }
}

#[derive(FromBytes, IntoBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct CardHeader {
    serial: [u8; 12],
    format_time: U64,
    reserved: [u8; 12],
    device_id: U16,
    size_mbits: U16,
    encoding: U16,
    unused: [u8; 0x1d6],
    checksum: Checksum,
}

const _: () = assert!(size_of::<CardHeader>() == 0x200);
const _: () = assert!(offset_of!(CardHeader, encoding) == 0x24);

#[derive(Clone, FromBytes, IntoBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct DirectoryBlock {
    entries: [GciDirent; DIRECTORY_ENTRIES],
    unused: [u8; 0x3a],
    update_counter: I16,
    checksum: Checksum,
}

const _: () = assert!(size_of::<DirectoryBlock>() == BLOCK_SIZE);
const _: () = assert!(offset_of!(DirectoryBlock, update_counter) == 0x1ffa);

#[derive(Clone, FromBytes, IntoBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct BlockAllocTable {
    checksum: Checksum,
    update_counter: I16,
    free_blocks: U16,
    last_allocated: U16,
    map: [U16; MAX_BLOCKS as usize],
}

const _: () = assert!(size_of::<BlockAllocTable>() == BLOCK_SIZE);
const _: () = assert!(offset_of!(BlockAllocTable, map) == 0x0a);

trait Checksummed: IntoBytes + Immutable {
    fn checked(&self) -> &[u8];

    fn stored(&self) -> &Checksum;

    fn stored_mut(&mut self) -> &mut Checksum;

    fn is_valid(&self) -> bool {
        Checksum::of(self.checked()) == *self.stored()
    }

    fn seal(&mut self) {
        let checksum = Checksum::of(self.checked());
        *self.stored_mut() = checksum;
    }
}

impl Checksummed for CardHeader {
    fn checked(&self) -> &[u8] {
        &self.as_bytes()[..offset_of!(Self, checksum)]
    }

    fn stored(&self) -> &Checksum {
        &self.checksum
    }

    fn stored_mut(&mut self) -> &mut Checksum {
        &mut self.checksum
    }
}

trait CardTable: Checksummed + FromBytes + KnownLayout + Clone {
    const FIRST_BLOCK: usize;

    const NAME: &'static str;

    fn counter(&self) -> i16;
}

impl Checksummed for DirectoryBlock {
    fn checked(&self) -> &[u8] {
        &self.as_bytes()[..offset_of!(Self, checksum)]
    }

    fn stored(&self) -> &Checksum {
        &self.checksum
    }

    fn stored_mut(&mut self) -> &mut Checksum {
        &mut self.checksum
    }
}

impl CardTable for DirectoryBlock {
    const FIRST_BLOCK: usize = 1;

    const NAME: &'static str = "directory";

    fn counter(&self) -> i16 {
        self.update_counter.get()
    }
}

impl Checksummed for BlockAllocTable {
    fn checked(&self) -> &[u8] {
        &self.as_bytes()[size_of::<Checksum>()..]
    }

    fn stored(&self) -> &Checksum {
        &self.checksum
    }

    fn stored_mut(&mut self) -> &mut Checksum {
        &mut self.checksum
    }
}

impl CardTable for BlockAllocTable {
    const FIRST_BLOCK: usize = 3;

    const NAME: &'static str = "allocation table";

    fn counter(&self) -> i16 {
        self.update_counter.get()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("the memory-card image has an invalid geometry")]
    InvalidGeometry,
    #[error("the memory-card header is invalid")]
    InvalidHeader,
    #[error("both copies of the memory-card {0} are invalid")]
    InvalidCopies(&'static str),
    #[error("the memory-card allocation chain is invalid")]
    InvalidAllocation,
    #[error("the memory card contains duplicate save identities")]
    DuplicateIdentity,
    #[error(transparent)]
    Gci(#[from] gci::ParseError),
    #[error("the selected saves require {required} blocks but the card has {available}")]
    CardFull { required: usize, available: u16 },
    #[error("the selected saves require more than 127 directory entries")]
    DirectoryFull,
    #[error("memory-card view is read-only")]
    ReadOnly,
    #[error("the save region has no known GameCube memory-card encoding")]
    UnknownEncoding,
    #[error("the save encoding is incompatible with the memory-card header")]
    EncodingMismatch,
}

pub struct MemoryCard<'a> {
    bytes: CardBytes<'a>,
    capacity_blocks: u16,
    encoding: Option<bool>,
}

impl<'a> MemoryCard<'a> {
    fn validate(bytes: &[u8], blocks: u32) -> Result<(u16, bool), ParseError> {
        let capacity_blocks = u16::try_from(blocks).map_err(|_| ParseError::InvalidGeometry)?;
        let physical_blocks = usize::from(capacity_blocks) + 5;
        if capacity_blocks > MAX_BLOCKS
            || physical_blocks % 16 != 0
            || bytes.len() != physical_blocks * BLOCK_SIZE
        {
            return Err(ParseError::InvalidGeometry);
        }
        let size_mbits = (physical_blocks / 16) as u16;
        let (header, _) =
            CardHeader::ref_from_prefix(bytes).map_err(|_| ParseError::InvalidHeader)?;
        let encoding = match header.encoding.get() {
            0 => false,
            1 => true,
            _ => return Err(ParseError::InvalidHeader),
        };
        if header.size_mbits.get() != size_mbits || !header.is_valid() {
            return Err(ParseError::InvalidHeader);
        }
        Ok((capacity_blocks, encoding))
    }

    fn region_encoding(region: Region) -> Result<bool, ParseError> {
        match region {
            Region::Japan => Ok(true),
            Region::Usa | Region::Pal => Ok(false),
            Region::Unknown(_) => Err(ParseError::UnknownEncoding),
        }
    }

    fn header_mut(bytes: &mut [u8]) -> &mut CardHeader {
        CardHeader::mut_from_prefix(bytes)
            .expect("a memory card starts with its header")
            .0
    }

    pub(in crate::impls::gamecube) fn initialize_header(
        &mut self,
        id: Uuid,
        region: Region,
    ) -> Result<(), ParseError> {
        let header = Self::header_mut(self.bytes.as_mut_slice().ok_or(ParseError::ReadOnly)?);
        let id = id.as_bytes();
        header.serial.copy_from_slice(&id[..12]);
        header.format_time = U64::from_bytes(id[8..16].try_into().unwrap());
        header.reserved = [0; 12];
        self.initialize_encoding(Self::region_encoding(region)?);
        Ok(())
    }

    fn has_saves(&self) -> Result<bool, ParseError> {
        Ok(self
            .active::<DirectoryBlock>()?
            .entries
            .iter()
            .any(GciDirent::is_used))
    }

    fn initialize_encoding(&mut self, encoding: bool) {
        let header = Self::header_mut(self.bytes.as_mut_slice().expect("checked mutable"));
        header.encoding = U16::new(u16::from(encoding));
        header.seal();
        self.encoding = Some(encoding);
    }

    fn active<T: CardTable>(&self) -> Result<&T, ParseError> {
        let bytes = self.bytes.as_slice();
        let block = |index: usize| {
            T::ref_from_bytes(&bytes[index * BLOCK_SIZE..(index + 1) * BLOCK_SIZE])
                .expect("a card table is one block")
        };
        let first = block(T::FIRST_BLOCK);
        let second = block(T::FIRST_BLOCK + 1);
        match (first.is_valid(), second.is_valid()) {
            (false, false) => Err(ParseError::InvalidCopies(T::NAME)),
            (true, false) => Ok(first),
            (false, true) => Ok(second),
            (true, true) => Ok(if first.counter() >= second.counter() {
                first
            } else {
                second
            }),
        }
    }

    fn store<T: CardTable>(&mut self, table: &T) {
        let bytes = self.bytes.as_mut_slice().expect("checked mutable");
        for index in [T::FIRST_BLOCK, T::FIRST_BLOCK + 1] {
            bytes[index * BLOCK_SIZE..(index + 1) * BLOCK_SIZE].copy_from_slice(table.as_bytes());
        }
    }

    fn tables(&self) -> Result<(&DirectoryBlock, &BlockAllocTable, usize), ParseError> {
        let directory = self.active::<DirectoryBlock>()?;
        let bat = self.active::<BlockAllocTable>()?;
        let allocated_blocks = bat.map[..usize::from(self.capacity_blocks)]
            .iter()
            .filter(|next| next.get() != 0)
            .count();
        if usize::from(bat.free_blocks.get()) + allocated_blocks
            != usize::from(self.capacity_blocks)
        {
            return Err(ParseError::InvalidAllocation);
        }
        Ok((directory, bat, allocated_blocks))
    }

    fn entries(directory: &DirectoryBlock) -> impl Iterator<Item = &GciDirent> {
        directory.entries.iter().filter(|entry| entry.is_used())
    }

    fn chain(&self, entry: &GciDirent, bat: &BlockAllocTable) -> Result<Vec<u16>, ParseError> {
        let count = entry.block_count.get();
        let mut block = entry.first_block.get();
        if count == 0 || count > self.capacity_blocks {
            return Err(ParseError::InvalidAllocation);
        }
        let mut chain = Vec::with_capacity(usize::from(count));
        let mut seen = vec![false; usize::from(self.capacity_blocks)];
        for index in 0..count {
            if !(5..self.capacity_blocks + 5).contains(&block)
                || std::mem::replace(&mut seen[usize::from(block - 5)], true)
            {
                return Err(ParseError::InvalidAllocation);
            }
            chain.push(block);
            let next = bat.map[usize::from(block - 5)].get();
            if (index + 1 == count) != (next == 0xffff) || next == 0 {
                return Err(ParseError::InvalidAllocation);
            }
            block = next;
        }
        Ok(chain)
    }

    fn read_save(&self, entry: &GciDirent, chain: &[u16]) -> Result<Save<'static>, ParseError> {
        let mut bytes = Vec::with_capacity(gci::DIRENT_SIZE + chain.len() * BLOCK_SIZE);
        bytes.extend_from_slice(entry.as_bytes());
        for block in chain {
            let offset = usize::from(*block) * BLOCK_SIZE;
            bytes.extend_from_slice(&self.bytes.as_slice()[offset..offset + BLOCK_SIZE]);
        }
        let save = Save::new(bytes)?;
        if self.encoding != Some(Self::region_encoding(save.region())?) {
            return Err(ParseError::EncodingMismatch);
        }
        Ok(save)
    }

    fn allocate(&self, bat: &BlockAllocTable, required: u16) -> Result<Vec<u16>, ParseError> {
        let last_allocated = bat.last_allocated.get();
        let first_candidate = if (5..self.capacity_blocks + 5).contains(&last_allocated) {
            last_allocated - 4
        } else {
            0
        };
        let mut allocation = Vec::with_capacity(usize::from(required));
        for step in 0..self.capacity_blocks {
            let index = (first_candidate + step) % self.capacity_blocks;
            if bat.map[usize::from(index)].get() == 0 {
                allocation.push(index + 5);
                if allocation.len() == usize::from(required) {
                    break;
                }
            }
        }
        if allocation.len() != usize::from(required) {
            return Err(ParseError::InvalidAllocation);
        }
        Ok(allocation)
    }
}

impl<'a> RawMemoryCardImage<'a> for MemoryCard<'a> {
    type Error = ParseError;
    type Identity = Vec<u8>;
    type Save<'card> = Save<'card>;

    const BLOCK_SIZE: u64 = BLOCK_SIZE as u64;
    const MAX_BLOCKS: u32 = MAX_BLOCKS as u32;

    fn empty(blocks: u32) -> Result<Self, Self::Error> {
        let capacity_blocks = u16::try_from(blocks).map_err(|_| ParseError::InvalidGeometry)?;
        let physical_blocks = usize::from(capacity_blocks) + 5;
        if capacity_blocks > MAX_BLOCKS || physical_blocks % 16 != 0 {
            return Err(ParseError::InvalidGeometry);
        }

        let mut bytes = vec![0xff; physical_blocks * BLOCK_SIZE];
        let header = Self::header_mut(&mut bytes);
        header.serial = [0; 12];
        header.format_time = U64::ZERO;
        header.reserved = [0; 12];
        header.device_id = U16::ZERO;
        header.size_mbits = U16::new(u16::try_from(physical_blocks / 16).unwrap());
        header.encoding = U16::ZERO;
        header.seal();

        let mut directory =
            DirectoryBlock::read_from_bytes(&[0xff; BLOCK_SIZE]).expect("a directory is one block");
        directory.update_counter = I16::ZERO;
        directory.seal();
        let mut bat = BlockAllocTable::new_zeroed();
        bat.free_blocks = U16::new(capacity_blocks);
        bat.last_allocated = U16::new(4);
        bat.seal();

        let mut card = Self {
            bytes: CardBytes::Owned(bytes),
            capacity_blocks,
            encoding: None,
        };
        card.store(&directory);
        card.store(&bat);
        Ok(card)
    }

    fn new(bytes: &'a [u8], blocks: u32) -> Result<Self, Self::Error> {
        let (capacity_blocks, header_encoding) = Self::validate(bytes, blocks)?;
        let mut card = Self {
            bytes: CardBytes::Borrowed(bytes),
            capacity_blocks,
            encoding: Some(header_encoding),
        };
        if !card.has_saves()? {
            card.encoding = None;
        }
        Ok(card)
    }

    fn into_owned(self) -> Vec<u8> {
        self.bytes.into_owned()
    }

    fn saves(&self) -> Result<Vec<Self::Save<'_>>, Self::Error> {
        let (directory, bat, allocated_blocks) = self.tables()?;
        let mut used_blocks = HashSet::new();
        let mut identities = HashSet::new();
        let mut saves = Vec::new();
        for entry in Self::entries(directory) {
            let chain = self.chain(entry, bat)?;
            if !chain.iter().all(|block| used_blocks.insert(*block)) {
                return Err(ParseError::InvalidAllocation);
            }
            let save = self.read_save(entry, &chain)?;
            if !identities.insert(save.identity()) {
                return Err(ParseError::DuplicateIdentity);
            }
            saves.push(save);
        }
        if used_blocks.len() != allocated_blocks {
            return Err(ParseError::InvalidAllocation);
        }
        Ok(saves)
    }

    fn lenient_saves(&self) -> Result<Vec<(Self::Identity, Option<Self::Save<'_>>)>, Self::Error> {
        let (directory, bat, _) = self.tables()?;
        let chains = Self::entries(directory)
            .map(|entry| (entry, self.chain(entry, bat).ok()))
            .collect::<Vec<_>>();
        let owners = chains
            .iter()
            .filter_map(|(_, chain)| chain.as_ref())
            .flatten()
            .copied()
            .collect::<ClaimCounts<_>>();
        Ok(chains
            .into_iter()
            .map(|(entry, chain)| {
                let save = chain
                    .filter(|chain| chain.iter().all(|block| owners.unique(block)))
                    .and_then(|chain| self.read_save(entry, &chain).ok());
                (entry.identity(), save)
            })
            .collect())
    }

    fn append_save(&mut self, save: Self::Save<'_>) -> Result<(), Self::Error> {
        if self.bytes.as_mut_slice().is_none() {
            return Err(ParseError::ReadOnly);
        }
        if self
            .saves()?
            .iter()
            .any(|existing| existing.identity() == save.identity())
        {
            return Err(ParseError::DuplicateIdentity);
        }
        let save_encoding = Self::region_encoding(save.region())?;
        if self
            .encoding
            .is_some_and(|encoding| encoding != save_encoding)
        {
            return Err(ParseError::EncodingMismatch);
        }

        let mut directory = self.active::<DirectoryBlock>()?.clone();
        let mut bat = self.active::<BlockAllocTable>()?.clone();
        let directory_index = directory
            .entries
            .iter()
            .position(|entry| !entry.is_used())
            .ok_or(ParseError::DirectoryFull)?;
        let required = save.block_count();
        let available = bat.free_blocks.get();
        if required > available {
            return Err(ParseError::CardFull {
                required: usize::from(required),
                available,
            });
        }
        let allocation = self.allocate(&bat, required)?;

        if self.encoding.is_none() {
            self.initialize_encoding(save_encoding);
        }

        let entry = &mut directory.entries[directory_index];
        *entry = *save.dirent();
        entry.first_block = U16::new(allocation[0]);
        for (index, &block) in allocation.iter().enumerate() {
            let source = index * BLOCK_SIZE;
            let destination = usize::from(block) * BLOCK_SIZE;
            self.bytes.as_mut_slice().expect("checked mutable")
                [destination..destination + BLOCK_SIZE]
                .copy_from_slice(&save.data()[source..source + BLOCK_SIZE]);
            let next = allocation.get(index + 1).copied().unwrap_or(0xffff);
            bat.map[usize::from(block - 5)] = U16::new(next);
        }

        directory.update_counter = I16::new(directory.update_counter.get().wrapping_add(1));
        directory.seal();

        bat.update_counter = I16::new(bat.update_counter.get().wrapping_add(1));
        bat.free_blocks = U16::new(available - required);
        bat.last_allocated = U16::new(allocation[allocation.len() - 1]);
        bat.seal();

        self.store(&directory);
        self.store(&bat);
        Ok(())
    }
}
