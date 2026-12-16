use std::collections::HashSet;
use std::fmt;
use std::io::Cursor;
use std::path::PathBuf;
use std::time::Duration;

use futures::StreamExt;
use jiff::Timestamp;

use super::{CanonicalMemoryCard, MemoryCardCodec};
use crate::savegame::{
    Package, SaveBlob, SaveBlobStream, SaveDepotId, SaveDescriptor, icons::SaveIcon,
};
use crate::{BoxFuture, Error, MemoryCard, MemoryCardView, Reconcile, Storage};

pub(crate) struct HexName<const N: usize>(pub(crate) [u8; N]);

impl<const N: usize> HexName<N> {
    pub(crate) fn parse(name: &str) -> Option<Self> {
        if name.len() != N * 2 {
            return None;
        }
        let mut bytes = [0; N];
        for (byte, digits) in bytes.iter_mut().zip(name.as_bytes().chunks_exact(2)) {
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

pub(crate) trait SaveFileCodec: Send + Sync + Sized + 'static {
    type Save: SaveFile;

    const PLATFORM: &'static str;

    const RAW_RECONCILE_NAME: &'static str;

    const NAME: &'static str;

    const DEBUG_NAME: &'static str;

    fn saves(card: &CanonicalMemoryCard<Self>) -> Vec<Self::Save>;

    fn infer_save_depot(package: &Package) -> SaveDepotId;

    fn describe_save(
        card: &CanonicalMemoryCard<Self>,
        save: &Self::Save,
    ) -> Result<SaveDescriptor, Error>;

    fn read_icon(
        card: &CanonicalMemoryCard<Self>,
        save: &Self::Save,
    ) -> Result<Option<SaveIcon>, Error> {
        let _ = (card, save);
        Ok(None)
    }

    fn save_blocks(bytes: &[u8]) -> Result<u64, Error>;

    fn project(
        card: &CanonicalMemoryCard<Self>,
        primary: &[SaveDepotId],
    ) -> Result<(Vec<u8>, Vec<Self::Save>), Error>;

    fn reconcile(
        card: &CanonicalMemoryCard<Self>,
        primary: &[SaveDepotId],
    ) -> Result<Reconcile, Error>;
}

#[allow(private_bounds)]
impl<C: SaveFileCodec> CanonicalMemoryCard<C> {
    pub(crate) fn read_save(&self, save: &C::Save) -> Result<Vec<u8>, Error> {
        self.read_file(&save.data_path())
    }

    pub(crate) fn modified(&self, save: &C::Save) -> Option<Timestamp> {
        self.storage
            .metadata(&save.data_path())
            .ok()
            .map(|metadata| metadata.mtime)
    }
}

impl<C: SaveFileCodec> MemoryCardCodec for C {
    type Save = <C as SaveFileCodec>::Save;

    type Fingerprint = Vec<(u64, Option<(u64, Timestamp)>)>;

    const PLATFORM: &'static str = <C as SaveFileCodec>::PLATFORM;

    const RAW_RECONCILE_NAME: &'static str = <C as SaveFileCodec>::RAW_RECONCILE_NAME;

    const NAME: &'static str = <C as SaveFileCodec>::NAME;

    const DEBUG_NAME: &'static str = <C as SaveFileCodec>::DEBUG_NAME;

    const SETTLE: Duration = Duration::from_millis(50);

    fn saves(card: &CanonicalMemoryCard<Self>) -> Vec<Self::Save> {
        <C as SaveFileCodec>::saves(card)
    }

    fn depot_id(save: &Self::Save) -> SaveDepotId {
        save.depot_id()
    }

    fn infer_save_depot(package: &Package) -> SaveDepotId {
        <C as SaveFileCodec>::infer_save_depot(package)
    }

    fn describe_save(
        card: &CanonicalMemoryCard<Self>,
        save: &Self::Save,
    ) -> Result<SaveDescriptor, Error> {
        <C as SaveFileCodec>::describe_save(card, save)
    }

    fn read_icon(
        card: &CanonicalMemoryCard<Self>,
        save: &Self::Save,
    ) -> Result<Option<SaveIcon>, Error> {
        <C as SaveFileCodec>::read_icon(card, save)
    }

    fn blocks(
        card: &CanonicalMemoryCard<Self>,
        saves: &[Self::Save],
    ) -> Result<Option<u64>, Error> {
        let mut blocks = 0;
        for save in saves {
            blocks += C::save_blocks(&card.read_save(save)?)?;
        }
        Ok(Some(blocks))
    }

    fn blobs(card: &CanonicalMemoryCard<Self>, save: Self::Save) -> Result<Vec<SaveBlob>, Error> {
        let bytes = card.read_save(&save)?;
        Ok(vec![SaveBlob {
            target_path: PathBuf::from(save.data_path()),
            blake3: *blake3::hash(&bytes).as_bytes(),
            bytes,
        }])
    }

    fn snapshot(card: &CanonicalMemoryCard<Self>, saves: &[SaveDepotId]) -> Self::Fingerprint {
        let ids = saves.iter().map(|id| id.0).collect::<HashSet<_>>();
        <C as SaveFileCodec>::saves(card)
            .into_iter()
            .filter(|save| ids.is_empty() || ids.contains(&save.depot_id().0))
            .map(|save| {
                let metadata = card
                    .storage
                    .metadata(&save.data_path())
                    .ok()
                    .map(|metadata| (metadata.len, metadata.mtime));
                (save.depot_id().0, metadata)
            })
            .collect()
    }

    fn install_save<'a>(
        card: &'a CanonicalMemoryCard<Self>,
        blobs: SaveBlobStream<'a>,
    ) -> BoxFuture<'a, Result<SaveDescriptor, Error>> {
        Box::pin(async move {
            let mut blobs = blobs;
            let mut representative = None::<Self::Save>;
            while let Some(blob) = blobs.next().await {
                let target = blob.target_path.to_string_lossy().replace('\\', "/");
                let save = <Self::Save as SaveFile>::from_data_path(&target)
                    .ok_or_else(|| Error::InvalidPath(target.clone()))?;
                if representative
                    .as_ref()
                    .is_some_and(|first| first.depot_id() != save.depot_id())
                {
                    return Err(Error::Unsupported(format!(
                        "a {} save install may contain only one depot",
                        <C as SaveFileCodec>::NAME
                    )));
                }
                C::save_blocks(&blob.bytes)?;
                let written = card
                    .storage
                    .install_file(Box::new(Cursor::new(blob.bytes)), &save.data_path())
                    .await?;
                if written.blake3 != blob.blake3 {
                    return Err(Error::IntegrityMatchFailed { failed: target });
                }
                representative.get_or_insert(save);
            }
            let save = representative.ok_or(Error::InstallIncomplete)?;
            <C as SaveFileCodec>::describe_save(card, &save)
        })
    }

    fn reconcile(
        card: &CanonicalMemoryCard<Self>,
        primary: &[SaveDepotId],
    ) -> Result<Reconcile, Error> {
        <C as SaveFileCodec>::reconcile(card, primary)
    }

    fn view(
        card: &CanonicalMemoryCard<Self>,
        primary: &[SaveDepotId],
        format: &str,
    ) -> Result<MemoryCardView, Error> {
        if format != "raw" {
            return Err(Error::Unsupported(format!(
                "{} memory cards do not support the '{format}' format",
                <C as SaveFileCodec>::NAME
            )));
        }
        card.raw_view(primary)
    }

    fn raw_image(
        card: &CanonicalMemoryCard<Self>,
        primary: &[SaveDepotId],
    ) -> Result<Vec<u8>, Error> {
        Ok(C::project(card, primary)?.0)
    }
}
