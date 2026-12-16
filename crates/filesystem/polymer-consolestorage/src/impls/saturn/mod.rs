mod raw;

use self::raw::{BackupRam, DATA_BLOCKS, FileHeader, Save};
use crate::Error;
use crate::impls::{
    DreamcastProductId,
    memorycard::{
        BackupFormat, CanonicalMemoryCard, DecodedBackup, OwnedBackup, RawMemoryCardImage,
    },
};

impl From<raw::ParseError> for Error {
    fn from(error: raw::ParseError) -> Self {
        Self::MalformedMetadata {
            file: "Saturn backup RAM".to_owned(),
            reason: error.to_string(),
        }
    }
}

pub struct Saturn;

pub type SaturnBackupRam = CanonicalMemoryCard<OwnedBackup<Saturn>>;

impl BackupFormat for Saturn {
    const PLATFORM: &'static str = "SEGA_SAT";

    const RAW_RECONCILE_NAME: &'static str = "saturn-backup-ram";

    const NAME: &'static str = "Saturn";

    const DEBUG_NAME: &'static str = "SaturnBackupRam";

    const DATA_BLOCKS: usize = DATA_BLOCKS;

    fn owner(serial: &str) -> Option<DreamcastProductId> {
        DreamcastProductId::new(serial.as_bytes())
    }

    fn blocks(save: &[u8], _index: usize) -> Result<usize, Error> {
        Ok(Save::from_canonical(save)?.blocks())
    }

    fn describe(save: &[u8]) -> Result<(String, String), Error> {
        let save = Save::from_canonical(save)?;
        let name = FileHeader::text(&save.header().name);
        let comment = save.header().comment();
        let title = if comment.is_empty() {
            name.clone()
        } else {
            comment
        };
        Ok((title, name))
    }

    fn image(saves: &[Vec<u8>]) -> Result<Vec<u8>, Error> {
        let saves = saves
            .iter()
            .map(|save| Save::from_canonical(save))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(BackupRam::empty(DATA_BLOCKS as u32)?.with_saves(saves)?)
    }

    fn decode(image: &[u8]) -> Option<DecodedBackup> {
        let ram = BackupRam::new(image, DATA_BLOCKS as u32).ok()?;
        let saves = ram.lenient_saves().ok()?;
        Some(
            saves
                .into_iter()
                .map(|(name, save)| (name, save.map(|save| save.canonical())))
                .collect(),
        )
    }
}
