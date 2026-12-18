use std::fmt;

use crate::savegame::SaveDepotId;

pub(crate) struct HexName<const N: usize>(pub(crate) [u8; N]);

impl<const N: usize> HexName<N> {
    pub(crate) fn parse(name: &str) -> Option<Self> {
        if name.len() != N * 2 {
            return None;
        }
        let mut bytes = [0; N];
        for (byte, digits) in bytes.iter_mut().zip(name.as_bytes().as_chunks::<2>().0) {
            *byte = u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?;
        }
        Some(Self(bytes))
    }
}

impl<const N: usize> fmt::Display for HexName<N> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0
            .iter()
            .try_for_each(|byte| write!(formatter, "{byte:02x}"))
    }
}

pub(crate) trait SaveFile: Sized + Send + Sync {
    fn from_data_path(path: &str) -> Option<Self>;

    fn data_path(&self) -> String;

    fn depot_id(&self) -> SaveDepotId;
}
