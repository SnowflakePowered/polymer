use std::borrow::Cow;
use std::fmt;

use encoding_rs::SHIFT_JIS;
use zerocopy::byteorder::little_endian::{U16, U32};
use zerocopy::{FromBytes, Immutable, IntoBytes, KnownLayout, Unaligned};

pub(super) const DIRENT_SIZE: usize = 512;
pub(super) const FILE_MODE: u16 = 0x0010;
pub(super) const DIRECTORY_MODE: u16 = 0x0020;
pub(super) const USED_MODE: u16 = 0x8000;
pub(super) const DEFAULT_DIRECTORY_MODE: u16 = 0x8427;
pub(super) const DEFAULT_FILE_MODE: u16 = 0x8497;

#[derive(FromBytes, IntoBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
pub(super) struct Dirent {
    pub(super) mode: U16,
    pub(super) unused: U16,
    pub(super) length: U32,
    pub(super) created: [u8; 8],
    pub(super) cluster: U32,
    pub(super) directory_entry: U32,
    pub(super) modified: [u8; 8],
    pub(super) attributes: U32,
    pub(super) reserved: [u8; 28],
    pub(super) name: [u8; 32],
    pub(super) unused_tail: [u8; 416],
}

const _: () = assert!(size_of::<Dirent>() == DIRENT_SIZE);

impl Dirent {
    pub(super) fn mode(&self) -> u16 {
        self.mode.get()
    }

    pub(super) fn length(&self) -> usize {
        self.length.get() as usize
    }

    pub(super) fn cluster(&self) -> Option<usize> {
        (self.cluster.get() != u32::MAX).then_some(self.cluster.get() as usize)
    }

    pub(super) fn directory_entry(&self) -> usize {
        self.directory_entry.get() as usize
    }

    pub(super) fn attributes(&self) -> u32 {
        self.attributes.get()
    }

    pub(super) fn name(&self) -> Cow<'_, str> {
        let (name, _) = SHIFT_JIS.decode_without_bom_handling(self.name_bytes());
        name
    }

    pub(super) fn name_bytes(&self) -> &[u8] {
        let end = self
            .name
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(self.name.len());
        &self.name[..end]
    }

    pub(super) fn is_used(&self) -> bool {
        self.mode() & USED_MODE != 0
    }

    pub(super) fn is_file(&self) -> bool {
        self.mode() & FILE_MODE != 0
    }

    pub(super) fn is_directory(&self) -> bool {
        self.mode() & DIRECTORY_MODE != 0
    }
}

impl fmt::Debug for Dirent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Dirent")
            .field("mode", &format_args!("{:#06x}", self.mode()))
            .field("length", &self.length())
            .field("created", &self.created)
            .field("cluster", &self.cluster())
            .field("directory_entry", &self.directory_entry())
            .field("modified", &self.modified)
            .field("attributes", &self.attributes())
            .field("name", &self.name())
            .finish()
    }
}
