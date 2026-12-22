use zerocopy::{FromBytes, Immutable, KnownLayout};

const NAME_OFFSET: usize = 16;
const PE_SIGNATURE: usize = 4;
const IMAGE_SCN_MEM_EXECUTE: u32 = 0x2000_0000;

#[derive(FromBytes, Immutable, KnownLayout)]
#[repr(C)]
struct FileHeader {
    machine: u16,
    sections: u16,
    timestamp: u32,
    symbols: u32,
    symbol_count: u32,
    optional_header: u16,
    characteristics: u16,
}

#[derive(FromBytes, Immutable, KnownLayout)]
#[repr(C)]
struct SectionHeader {
    name: [u8; 8],
    virtual_size: u32,
    virtual_address: u32,
    raw_size: u32,
    raw_address: u32,
    relocations: u32,
    line_numbers: u32,
    relocation_count: u16,
    line_number_count: u16,
    characteristics: u32,
}

#[derive(FromBytes, Immutable, KnownLayout)]
#[repr(C)]
struct Locator {
    signature: u32,
    offset: u32,
    constructor: u32,
    descriptor: u32,
    hierarchy: u32,
    own: u32,
}

pub(crate) struct Image {
    base: usize,
    bytes: &'static [u8],
}

impl Image {
    pub(crate) unsafe fn at(base: usize) -> Self {
        let headers = unsafe { *((base + 0x3c) as *const u32) } as usize;
        let size = unsafe { *((base + headers + 0x50) as *const u32) } as usize;
        Self {
            base,
            bytes: unsafe { std::slice::from_raw_parts(base as *const u8, size) },
        }
    }

    pub(crate) fn vtables(&self, type_name: &str) -> Vec<(u32, usize)> {
        let name = [type_name.as_bytes(), &[0]].concat();
        let Some(descriptor) = self
            .bytes
            .windows(name.len())
            .position(|window| window == name)
            .and_then(|position| position.checked_sub(NAME_OFFSET))
            .and_then(|descriptor| u32::try_from(descriptor).ok())
        else {
            return Vec::new();
        };
        (0..self.bytes.len().saturating_sub(size_of::<Locator>()))
            .step_by(4)
            .filter_map(|offset| {
                let (locator, _) = Locator::read_from_prefix(&self.bytes[offset..]).ok()?;
                if locator.signature != 1
                    || locator.descriptor != descriptor
                    || locator.own as usize != offset
                {
                    return None;
                }
                let address = (self.base + offset).to_ne_bytes();
                let slot = self
                    .bytes
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .position(|chunk| *chunk == address)?;
                Some((locator.offset, self.base + (slot + 1) * 8))
            })
            .collect()
    }

    /// The image as MinGW builds lay out RTTI, with the Itanium ABI.
    pub(crate) fn itanium(&self) -> super::super::itanium::Image {
        super::super::itanium::Image {
            sections: vec![self.bytes],
            code: self.code().unwrap_or(0..0),
        }
    }

    /// The span of the image's executable sections.
    fn code(&self) -> Option<std::ops::Range<usize>> {
        let (headers, _) = u32::read_from_prefix(self.bytes.get(0x3c..)?).ok()?;
        let file = self.bytes.get(headers as usize + PE_SIGNATURE..)?;
        let (header, rest) = FileHeader::ref_from_prefix(file).ok()?;
        let table = rest.get(usize::from(header.optional_header)..)?;
        let (sections, _) =
            <[SectionHeader]>::ref_from_prefix_with_elems(table, usize::from(header.sections))
                .ok()?;
        sections
            .iter()
            .filter(|section| section.characteristics & IMAGE_SCN_MEM_EXECUTE != 0)
            .map(|section| {
                let start = self.base + section.virtual_address as usize;
                start..start + section.virtual_size as usize
            })
            .reduce(|all, section| all.start.min(section.start)..all.end.max(section.end))
    }
}
