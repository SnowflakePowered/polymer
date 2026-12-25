use aes::cipher::{BlockDecryptMut, KeyIvInit, StreamCipher, block_padding::NoPadding};
use aes::{Aes128, Aes256};
use std::io::{self, Read};
use zerocopy::byteorder::little_endian::{U16, U32, U64};
use zerocopy::{FromBytes, Immutable, KnownLayout};

#[derive(FromBytes, Immutable, KnownLayout)]
#[repr(C)]
struct Header {
    magic: [u8; 4],
    version: U32,
    platform: u8,
    key_revision: u8,
    kind: U16,
    metadata: U32,
    header_size: U64,
    data_size: U64,
}

#[derive(FromBytes, Immutable, KnownLayout)]
#[repr(C)]
struct Metadata {
    signature_size: U64,
    signature_kind: U32,
    sections: U32,
    keys: U32,
    optional_size: U32,
    reserved: [u8; 8],
}

#[derive(FromBytes, Immutable, KnownLayout)]
#[repr(C)]
struct Section {
    offset: U64,
    size: U64,
    kind: U32,
    index: U32,
    hashed: U32,
    hash: U32,
    encrypted: U32,
    key: U32,
    iv: U32,
    compressed: U32,
}

/// A Vita system update package (SPKG) inside a PUP.
pub(super) struct Spkg;

impl Spkg {
    const KEY: [u8; 32] = [
        0x2E, 0x6F, 0x47, 0x51, 0xD1, 0x5B, 0x06, 0xC5, 0x1F, 0x57, 0x2A, 0x93, 0x06, 0xE5, 0x2D,
        0xD7, 0x00, 0x7E, 0xA5, 0x6A, 0x31, 0xD4, 0x59, 0xEC, 0x6D, 0x36, 0x81, 0xAB, 0x08, 0x62,
        0x55, 0x01,
    ];
    const IV: [u8; 16] = [
        0xB3, 0xD5, 0x41, 0xA5, 0x68, 0x75, 0x1D, 0xF8, 0xF4, 0x83, 0x3B, 0xAB, 0x4E, 0xFE, 0x05,
        0x37,
    ];
    pub const MAX_SIZE: u64 = 256 * 1024 * 1024;

    fn structure<T: FromBytes>(data: &[u8], offset: usize) -> io::Result<T> {
        T::read_from_prefix(
            data.get(offset..)
                .ok_or_else(|| io::Error::other("SCE offset outside package"))?,
        )
        .map(|(value, _)| value)
        .map_err(|_| io::Error::other("truncated SCE structure"))
    }

    /// The package type that follows the SCE header, if `bytes` begins an SPKG.
    pub fn kind(bytes: &[u8]) -> Option<u8> {
        let header: Header = Self::structure(bytes, 0).ok()?;
        (header.magic == *b"SCE\0" && header.version.get() == 3 && header.kind.get() == 3)
            .then(|| {
                let offset = usize::try_from(header.header_size.get())
                    .ok()?
                    .checked_add(4)?;
                bytes.get(offset).copied()
            })
            .flatten()
    }

    pub fn decrypt(bytes: &[u8]) -> io::Result<Vec<u8>> {
        let header: Header = Self::structure(bytes, 0)?;
        if Self::kind(bytes).is_none() || header.key_revision != 0 {
            return Err(io::Error::other("not a Vita system update package"));
        }
        let start = usize::try_from(header.metadata.get())
            .ok()
            .and_then(|offset| offset.checked_add(48))
            .ok_or_else(|| io::Error::other("invalid SCE metadata"))?;
        let end = usize::try_from(header.header_size.get()).map_err(io::Error::other)?;
        let info_end = start
            .checked_add(64)
            .ok_or_else(|| io::Error::other("invalid SCE metadata"))?;
        let mut info = bytes
            .get(start..info_end)
            .ok_or_else(|| io::Error::other("truncated SCE key"))?
            .to_vec();
        cbc::Decryptor::<Aes256>::new(&Self::KEY.into(), &Self::IV.into())
            .decrypt_padded_mut::<NoPadding>(&mut info)
            .map_err(|_| io::Error::other("invalid SCE key"))?;
        if info[16..32] != [0; 16] || info[48..64] != [0; 16] {
            return Err(io::Error::other("SCE metadata key padding mismatch"));
        }
        let mut metadata = bytes
            .get(info_end..end)
            .ok_or_else(|| io::Error::other("invalid SCE metadata range"))?
            .to_vec();
        metadata.truncate(metadata.len() / 16 * 16);
        cbc::Decryptor::<Aes128>::new_from_slices(&info[..16], &info[32..48])
            .map_err(|_| io::Error::other("invalid SCE metadata key"))?
            .decrypt_padded_mut::<NoPadding>(&mut metadata)
            .map_err(|_| io::Error::other("invalid SCE metadata"))?;
        Self::sections(bytes, &metadata)
    }

    fn sections(bytes: &[u8], metadata: &[u8]) -> io::Result<Vec<u8>> {
        let header: Metadata = Self::structure(metadata, 0)?;
        let count = header.sections.get() as usize;
        if count > metadata.len().saturating_sub(32) / 48 {
            return Err(io::Error::other("invalid SCE section table"));
        }
        let keys_start = 32 + count * 48;
        let keys = (header.keys.get() as usize)
            .checked_mul(16)
            .and_then(|size| metadata.get(keys_start..keys_start.checked_add(size)?))
            .ok_or_else(|| io::Error::other("truncated SCE key table"))?
            .as_chunks::<16>()
            .0;
        let mut encrypted = Vec::new();
        for index in 0..count {
            let section: Section = Self::structure(metadata, 32 + index * 48)?;
            if section.encrypted.get() == 3 {
                encrypted.push(section);
            }
        }
        match encrypted.as_slice() {
            [section] => Self::section(bytes, section, keys),
            _ => Err(io::Error::other("SPKG must have one encrypted section")),
        }
    }

    fn section(bytes: &[u8], section: &Section, keys: &[[u8; 16]]) -> io::Result<Vec<u8>> {
        let offset = usize::try_from(section.offset.get()).map_err(io::Error::other)?;
        let size = usize::try_from(section.size.get()).map_err(io::Error::other)?;
        let mut data = offset
            .checked_add(size)
            .and_then(|end| bytes.get(offset..end))
            .ok_or_else(|| io::Error::other("truncated SCE data"))?
            .to_vec();
        let key = |index: U32| {
            keys.get(index.get() as usize)
                .ok_or_else(|| io::Error::other("invalid SCE key index"))
        };
        ctr::Ctr128BE::<Aes128>::new_from_slices(key(section.key)?, key(section.iv)?)
            .map_err(|_| io::Error::other("invalid SCE section key"))?
            .apply_keystream(&mut data);
        match section.compressed.get() {
            1 => Ok(data),
            2 => {
                let mut result = Vec::new();
                flate2::read::ZlibDecoder::new(data.as_slice())
                    .take(Self::MAX_SIZE + 1)
                    .read_to_end(&mut result)?;
                if result.len() as u64 > Self::MAX_SIZE {
                    return Err(io::Error::other("system update package exceeds size limit"));
                }
                Ok(result)
            }
            _ => Err(io::Error::other("unsupported SCE compression")),
        }
    }
}
