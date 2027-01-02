mod delta;
mod format;
mod records;

pub use format::{Format, PatchFormat};
use formatkit_patch::bps::{BPS_MAGIC, BpsPatch};
use formatkit_patch::ups::UpsPatch;
use formatkit_patch::vli::decode_vli_from_slice;
pub use records::{PatchOverlay, Records};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("unsupported patch format")]
    Unsupported,
    #[error("invalid patch: {0}")]
    Invalid(String),
    #[error("patch exceeds the {0} limit")]
    Limit(&'static str),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Image {
    pub size: usize,
    pub crc32: u32,
}

impl Format {
    pub const MAX_BYTES: usize = 64 * 1024 * 1024;
    pub const MAX_IMAGE_BYTES: u64 = 16 << 30;
    const MAX_ACTIONS: usize = 2 * 1024 * 1024;

    pub fn identify(bytes: &[u8]) -> bool {
        [
            b"BPS1".as_slice(),
            b"UPS1",
            b"PATCH",
            b"IPS32",
            b"PPF10",
            b"PPF20",
            b"PPF30",
            b"APS1",
        ]
        .iter()
        .any(|m| bytes.starts_with(m))
            || bytes.starts_with(b"\xd6\xc3\xc4\0")
    }

    pub fn parse(bytes: &[u8]) -> Result<Box<dyn PatchFormat>, Error> {
        if bytes.len() > Self::MAX_BYTES {
            return Err(Error::Limit("patch size"));
        }
        if bytes.starts_with(BPS_MAGIC) {
            Self::check_budget(bytes)?;
            Ok(Box::new(
                BpsPatch::parse(bytes).map_err(|e| Error::Invalid(e.to_string()))?,
            ))
        } else if bytes.starts_with(b"UPS1") {
            Self::check_ups(bytes)?;
            Ok(Box::new(
                UpsPatch::parse(bytes).map_err(|e| Error::Invalid(e.to_string()))?,
            ))
        } else if bytes.starts_with(b"\xd6\xc3\xc4\0") {
            delta::Decoder::validate(bytes)?;
            Ok(Box::new(delta::Decoder(bytes.to_vec())))
        } else {
            Ok(Box::new(Records::parse(bytes)?))
        }
    }

    fn check_ups(bytes: &[u8]) -> Result<(), Error> {
        let body = &bytes[..bytes.len().saturating_sub(12)];
        let mut index = 4;
        let read = |index: &mut usize| {
            decode_vli_from_slice(body, index).map_err(|e| Error::Invalid(e.to_string()))
        };
        for _ in 0..2 {
            if read(&mut index)? > Self::MAX_IMAGE_BYTES {
                return Err(Error::Limit("image size"));
            }
        }
        let mut count = 0;
        while index < body.len() {
            count += 1;
            if count > Self::MAX_ACTIONS {
                return Err(Error::Limit("UPS records"));
            }
            read(&mut index)?;
            index += body[index..]
                .iter()
                .position(|&x| x == 0)
                .ok_or_else(|| Error::Invalid("unterminated UPS chunk".into()))?
                + 1;
        }
        Ok(())
    }

    fn check_budget(bytes: &[u8]) -> Result<(), Error> {
        let mut cursor = BPS_MAGIC.len();
        let body = &bytes[..bytes.len().saturating_sub(12)];
        let read = |cursor: &mut usize| {
            let n =
                decode_vli_from_slice(body, cursor).map_err(|e| Error::Invalid(e.to_string()))?;
            usize::try_from(n).map_err(|_| Error::Limit("integer size"))
        };
        for _ in 0..2 {
            if read(&mut cursor)? as u64 > Self::MAX_IMAGE_BYTES {
                return Err(Error::Limit("image size"));
            }
        }
        let metadata = read(&mut cursor)?;
        cursor = cursor.saturating_add(metadata);
        let mut actions = 0;
        while cursor < body.len() {
            actions += 1;
            if actions > Self::MAX_ACTIONS {
                return Err(Error::Limit("action count"));
            }
            let command = read(&mut cursor)?;
            match command & 3 {
                1 => cursor = cursor.saturating_add((command >> 2) + 1),
                2 | 3 => {
                    read(&mut cursor)?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}
