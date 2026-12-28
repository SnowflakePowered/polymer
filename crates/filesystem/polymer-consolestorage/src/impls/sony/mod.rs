pub(crate) mod import;
pub(crate) mod metadata;
pub(crate) mod pkg;
pub(crate) mod save_repo;

use crate::savegame::{Package, SaveDepotId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct TitleId {
    pub(crate) depot: SaveDepotId,
}

impl TitleId {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        let bytes = value.as_bytes();
        if bytes.len() != 9
            || !bytes[..4].iter().all(u8::is_ascii_uppercase)
            || !bytes[4..].iter().all(u8::is_ascii_digit)
        {
            return None;
        }
        let letters = bytes[..4]
            .iter()
            .fold(0_u64, |value, byte| value * 26 + u64::from(byte - b'A'));
        let number = value[4..].parse::<u64>().ok()?;
        Some(Self {
            depot: SaveDepotId((letters << 17) | number),
        })
    }

    /// The title ID a package names, from its content ID or its serial.
    pub(crate) fn code(package: &Package) -> Option<String> {
        [package.title_id(), package.serial()]
            .into_iter()
            .flatten()
            .find_map(|value| {
                let code = match value.as_bytes().get(6) {
                    Some(b'-') => value.get(7..16)?.to_owned(),
                    _ => value.replace('-', ""),
                };
                Self::parse(&code).map(|_| code)
            })
    }

    /// The title ID inside a Sony content ID such as `EP9000-PCSF00214_00-TEARAWAY00000000`.
    pub(crate) fn from_content_id(content_id: &str) -> Option<&str> {
        let id = content_id.as_bytes();
        (id.len() == 36
            && id
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            && id[6] == b'-'
            && id[16] == b'_'
            && id[17..19].iter().all(u8::is_ascii_digit)
            && id[19] == b'-'
            && Self::parse(&content_id[7..16]).is_some())
        .then(|| &content_id[7..16])
    }

    pub(crate) fn from_directory(name: &str) -> Option<Self> {
        Self::parse(name.get(..9)?)
    }
}
