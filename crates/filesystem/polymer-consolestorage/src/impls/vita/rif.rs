use crate::impls::sony::TitleId;
use crate::keys::{KeyIdentity, KeyRecord};
use std::io::Read;
use std::path::Path;
use zerocopy::byteorder::little_endian::U64;
use zerocopy::{FromBytes, Immutable, KnownLayout, Unaligned};

#[derive(FromBytes, Immutable, KnownLayout, Unaligned)]
#[repr(C)]
pub struct VitaRif {
    header: [u8; 8],
    account: U64,
    content_id: [u8; 0x30],
    key_table: [u8; 16],
    pub(super) klicensee: [u8; 16],
}

impl VitaRif {
    const FAKE_ACCOUNT: u64 = 0x0123_4567_89AB_CDEF;
    pub(super) const SIZE: usize = 512;

    pub(super) fn parse(bytes: &[u8]) -> Option<&Self> {
        let (rif, _) = Self::ref_from_prefix(bytes).ok()?;
        (bytes.len() == Self::SIZE && rif.account.get() == Self::FAKE_ACCOUNT).then_some(rif)
    }

    pub(super) fn id(&self) -> Option<&str> {
        std::str::from_utf8(self.content_id.split(|&b| b == 0).next()?).ok()
    }

    pub fn decode(bytes: Vec<u8>) -> Option<KeyRecord> {
        let id = Self::parse(&bytes)?.id()?;
        let title = TitleId::from_content_id(id)?;
        Some(KeyRecord {
            identity: KeyIdentity {
                namespace: "content".into(),
                id: id.to_owned(),
            },
            title_id: Some(title.to_owned()),
            bytes,
        })
    }

    pub fn read(path: &Path) -> Option<KeyRecord> {
        if !std::fs::symlink_metadata(path)
            .is_ok_and(|m| m.is_file() && m.len() == Self::SIZE as u64)
        {
            return None;
        }
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .ok()?
            .take(Self::SIZE as u64 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        Self::decode(bytes)
    }
}
