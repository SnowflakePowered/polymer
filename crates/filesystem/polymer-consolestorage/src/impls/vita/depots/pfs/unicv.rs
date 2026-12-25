use super::PfsFile;
use std::collections::HashMap;
use std::io;
use zerocopy::byteorder::little_endian::{U32, U64};
use zerocopy::{FromBytes, Immutable, KnownLayout, Unaligned};

#[derive(FromBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct DbHeader {
    magic: [u8; 8],
    version: U32,
    page_size: U32,
    unknown: [U32; 2],
    data_size: U64,
}

#[derive(FromBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct TableHeader {
    magic: [u8; 8],
    version: U32,
    page_size: U32,
    capacity: U32,
    sectors: U32,
    sector_size: U32,
    padding: U32,
    unknown: [u8; 20],
    seed: [u8; 20],
}

#[derive(FromBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
struct SignaturePage {
    tree_size: U32,
    signature_size: U32,
    count: U32,
    padding: U32,
}

/// One file's sector signature table in unicv.db.
pub(super) struct Table {
    pub version: u32,
    pub sectors: u32,
    pub sector_size: u32,
    pub seed: [u8; 20],
    capacity: u32,
}

/// The read-only gamedata integrity database, keyed by each table's page.
pub(super) struct UnicvDb {
    data: Vec<u8>,
    tables: HashMap<u32, Table>,
}

impl UnicvDb {
    const PAGE: usize = 0x400;
    const SIGNATURE: usize = 20;
    const MAX_SECTOR: u32 = 0x10_0000;
    const CAPACITY: u32 = ((Self::PAGE - size_of::<SignaturePage>()) / Self::SIGNATURE) as u32;

    fn malformed(message: &str) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, format!("unicv.db: {message}"))
    }

    pub fn read(data: Vec<u8>) -> io::Result<Self> {
        let (header, _) =
            DbHeader::read_from_prefix(&data).map_err(|_| Self::malformed("truncated"))?;
        let valid = header.magic == *b"SCEIRODB"
            && matches!(header.version.get(), 1 | 2)
            && header.page_size.get() as usize == Self::PAGE
            && data.len().is_multiple_of(Self::PAGE)
            && header.data_size.get().checked_add(Self::PAGE as u64) == Some(data.len() as u64);
        if !valid {
            return Err(Self::malformed("unsupported header"));
        }
        let tables = Self::tables(&data)?;
        Ok(Self { data, tables })
    }

    fn tables(data: &[u8]) -> io::Result<HashMap<u32, Table>> {
        let pages = data.len() / Self::PAGE;
        let mut tables = HashMap::new();
        let mut page = 1;
        while page < pages {
            let bytes = &data[page * Self::PAGE..][..Self::PAGE];
            if bytes.iter().all(|&byte| byte == 0) {
                page += 1;
                continue;
            }
            let table = Self::table(bytes)?;
            let next = page + 1 + table.sectors.div_ceil(table.capacity) as usize;
            tables.insert(page as u32, table);
            page = next;
        }
        match page == pages {
            true => Ok(tables),
            false => Err(Self::malformed("table runs past the end")),
        }
    }

    fn table(bytes: &[u8]) -> io::Result<Table> {
        let (header, _) =
            TableHeader::read_from_prefix(bytes).map_err(|_| Self::malformed("truncated"))?;
        let sector_size = header.sector_size.get();
        let valid = header.magic == *b"SCEIFTBL"
            && matches!(header.version.get(), 1 | 2)
            && header.page_size.get() as usize == Self::PAGE
            && header.capacity.get() == Self::CAPACITY
            && sector_size != 0
            && sector_size <= Self::MAX_SECTOR
            && sector_size % 16 == 0;
        match valid {
            true => Ok(Table {
                version: header.version.get(),
                sectors: header.sectors.get(),
                sector_size,
                seed: header.seed,
                capacity: header.capacity.get(),
            }),
            false => Err(Self::malformed("unsupported file table")),
        }
    }

    pub fn table_for(&self, file: &PfsFile) -> io::Result<&Table> {
        let table = self
            .tables
            .get(&file.table)
            .ok_or_else(|| Self::malformed(&format!("no table for {}", file.path)))?;
        match file.size.div_ceil(u64::from(table.sector_size)) == u64::from(table.sectors) {
            true => Ok(table),
            false => Err(Self::malformed(&format!(
                "sector count mismatch for {}",
                file.path
            ))),
        }
    }

    pub fn signature(&self, page: u32, table: &Table, sector: u32) -> io::Result<&[u8]> {
        let start = (page as usize + 1 + (sector / table.capacity) as usize) * Self::PAGE;
        let bytes = self
            .data
            .get(start..start + Self::PAGE)
            .ok_or_else(|| Self::malformed("truncated"))?;
        let (header, signatures) =
            SignaturePage::ref_from_prefix(bytes).map_err(|_| Self::malformed("truncated"))?;
        let index = sector % table.capacity;
        let valid =
            header.signature_size.get() as usize == Self::SIGNATURE && index < header.count.get();
        let offset = index as usize * Self::SIGNATURE;
        match valid {
            true => Ok(&signatures[offset..offset + Self::SIGNATURE]),
            false => Err(Self::malformed("bad signature page")),
        }
    }
}
