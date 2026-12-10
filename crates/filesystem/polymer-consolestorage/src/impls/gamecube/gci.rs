use std::borrow::Cow;

use encoding_rs::{SHIFT_JIS, WINDOWS_1252};
use zerocopy::byteorder::big_endian::{U16, U32};
use zerocopy::{FromBytes, Immutable, IntoBytes, KnownLayout, Unaligned};

use crate::impls::GameCubeDiscId;
use crate::savegame::SaveDepotId;

pub const DIRENT_SIZE: usize = 0x40;
pub const BLOCK_SIZE: usize = 0x2000;

#[derive(Clone, Copy, FromBytes, IntoBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
pub struct GciDirent {
    pub(crate) product_code: [u8; 6],
    pub(crate) unused: u8,
    pub(crate) banner_flags: u8,
    pub(crate) file_name: [u8; 32],
    pub(crate) modified: U32,
    pub(crate) image_offset: U32,
    pub(crate) icon_formats: U16,
    pub(crate) icon_speeds: U16,
    pub(crate) permissions: u8,
    pub(crate) copy_count: u8,
    pub(crate) first_block: U16,
    pub(crate) block_count: U16,
    pub(crate) reserved: U16,
    pub(crate) comment_address: U32,
}

const _: () = assert!(size_of::<GciDirent>() == DIRENT_SIZE);

impl GciDirent {
    pub(crate) fn is_used(&self) -> bool {
        self.product_code[..4] != [0xff; 4]
    }

    pub fn console_name(&self) -> &[u8] {
        let end = self
            .file_name
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(self.file_name.len());
        &self.file_name[..end]
    }

    pub(crate) fn identity(&self) -> Vec<u8> {
        let name = self.console_name();
        let mut identity = Vec::with_capacity(self.product_code.len() + name.len());
        identity.extend_from_slice(&self.product_code);
        identity.extend_from_slice(name);
        identity
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Region {
    Japan,
    Usa,
    Pal,
    Unknown(u8),
}

impl Region {
    pub fn from_country_code(code: u8) -> Self {
        match code.to_ascii_uppercase() {
            b'J' | b'K' | b'Q' | b'T' | b'W' => Self::Japan,
            b'B' | b'E' | b'N' => Self::Usa,
            b'D' | b'F' | b'H' | b'I' | b'L' | b'M' | b'P' | b'R' | b'S' | b'U' | b'V' | b'X'
            | b'Y' | b'Z' => Self::Pal,
            other => Self::Unknown(other),
        }
    }

    pub fn is_shift_jis(self) -> bool {
        self == Self::Japan
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("a GCI file is shorter than its 64-byte directory entry")]
    Truncated,
    #[error("the GCI directory entry is unused")]
    Unused,
    #[error("the GCI game and maker code is invalid")]
    InvalidGameCode,
    #[error("the GCI block count {0} is invalid")]
    InvalidBlockCount(u16),
    #[error("the GCI length is {actual} bytes but its directory entry requires {expected}")]
    Length { actual: usize, expected: usize },
}

#[derive(Clone)]
pub struct Save<'a> {
    bytes: Cow<'a, [u8]>,
}

impl<'a> Save<'a> {
    pub fn new(bytes: impl Into<Cow<'a, [u8]>>) -> Result<Self, ParseError> {
        let save = Self {
            bytes: bytes.into(),
        };
        save.validate()?;
        Ok(save)
    }

    fn validate(&self) -> Result<(), ParseError> {
        let (dirent, _) =
            GciDirent::ref_from_prefix(&self.bytes).map_err(|_| ParseError::Truncated)?;
        if !dirent.is_used() {
            return Err(ParseError::Unused);
        }
        GameCubeDiscId::new(&dirent.product_code).ok_or(ParseError::InvalidGameCode)?;
        let blocks = dirent.block_count.get();
        if blocks == 0 {
            return Err(ParseError::InvalidBlockCount(blocks));
        }
        let expected = DIRENT_SIZE + usize::from(blocks) * BLOCK_SIZE;
        if self.bytes.len() != expected {
            return Err(ParseError::Length {
                actual: self.bytes.len(),
                expected,
            });
        }
        Ok(())
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn into_owned(self) -> Save<'static> {
        Save {
            bytes: Cow::Owned(self.bytes.into_owned()),
        }
    }

    pub fn dirent(&self) -> &GciDirent {
        GciDirent::ref_from_prefix(&self.bytes)
            .expect("a validated GCI has a directory entry")
            .0
    }

    pub fn data(&self) -> &[u8] {
        &self.bytes[DIRENT_SIZE..]
    }

    pub fn block_count(&self) -> u16 {
        self.dirent().block_count.get()
    }

    pub fn game_code(&self) -> &[u8; 4] {
        self.dirent().product_code[..4]
            .try_into()
            .expect("four bytes")
    }

    pub fn maker_code(&self) -> &[u8; 2] {
        self.dirent().product_code[4..]
            .try_into()
            .expect("two bytes")
    }

    pub fn product_code(&self) -> GameCubeDiscId {
        GameCubeDiscId::new(&self.dirent().product_code)
            .expect("a validated GCI has a product code")
    }

    pub fn depot_id(&self) -> SaveDepotId {
        self.product_code().into()
    }

    pub fn region(&self) -> Region {
        Region::from_country_code(self.game_code()[3])
    }

    pub fn console_name(&self) -> &[u8] {
        self.dirent().console_name()
    }

    pub fn identity(&self) -> Vec<u8> {
        self.dirent().identity()
    }

    pub fn file_name(&self) -> String {
        let mut name = format!(
            "{}-{}-{}.gci",
            self.decode_text(self.maker_code()),
            self.decode_text(self.game_code()),
            self.decode_text(self.console_name())
        );
        for character in ['<', '>', ':', '"', '/', '\\', '|', '?', '*'] {
            name = name.replace(character, "_");
        }
        name.trim_end_matches(['.', ' ']).to_owned()
    }

    pub fn comments(&self) -> Option<(Cow<'_, str>, Cow<'_, str>)> {
        let address = self.dirent().comment_address.get();
        let comments = self.data().get(address as usize..address as usize + 0x40)?;
        Some((
            self.decode_text(&comments[..0x20]),
            self.decode_text(&comments[0x20..]),
        ))
    }

    fn decode_text<'text>(&self, text: &'text [u8]) -> Cow<'text, str> {
        let end = text
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(text.len());
        if self.region().is_shift_jis() {
            SHIFT_JIS.decode_without_bom_handling(&text[..end]).0
        } else {
            WINDOWS_1252.decode_without_bom_handling(&text[..end]).0
        }
    }
}

impl std::fmt::Debug for Save<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GameCubeGci")
            .field("game_code", &String::from_utf8_lossy(self.game_code()))
            .field("maker_code", &String::from_utf8_lossy(self.maker_code()))
            .field(
                "console_name",
                &String::from_utf8_lossy(self.console_name()),
            )
            .field("blocks", &self.block_count())
            .finish()
    }
}
