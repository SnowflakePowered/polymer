mod ecc;
mod raw;

use self::raw::{BackupRam, DATA_BLOCKS, Save};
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
            file: "Mega CD backup RAM".to_owned(),
            reason: error.to_string(),
        }
    }
}

pub struct MegaCd<const WITH_32X: bool>;

pub type MegaCdBackupRam = CanonicalMemoryCard<OwnedBackup<MegaCd<false>>>;

pub type MegaCd32xBackupRam = CanonicalMemoryCard<OwnedBackup<MegaCd<true>>>;

impl<const WITH_32X: bool> BackupFormat for MegaCd<WITH_32X> {
    const PLATFORM: &'static str = if WITH_32X { "SEGA_32X_CD" } else { "SEGA_CD" };

    const RAW_RECONCILE_NAME: &'static str = if WITH_32X {
        "mega-cd-32x-backup-ram"
    } else {
        "mega-cd-backup-ram"
    };

    const NAME: &'static str = if WITH_32X { "Mega CD 32X" } else { "Mega CD" };

    const DEBUG_NAME: &'static str = if WITH_32X {
        "MegaCd32xBackupRam"
    } else {
        "MegaCdBackupRam"
    };

    const DATA_BLOCKS: usize = DATA_BLOCKS;

    fn owner(serial: &str) -> Option<DreamcastProductId> {
        let product = serial.get(3..11).unwrap_or(serial).trim();
        DreamcastProductId::new(product.as_bytes())
    }

    fn blocks(save: &[u8], index: usize) -> Result<usize, Error> {
        Ok(Save::from_canonical(save)?.blocks() + index % 2)
    }

    fn describe(save: &[u8]) -> Result<(String, String), Error> {
        let title = Save::from_canonical(save)?.entry().title();
        Ok((title.clone(), title))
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
