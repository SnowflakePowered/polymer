use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;

use uuid::Uuid;

use crate::impls::battery::BatterySaveRepo;
use crate::impls::ctr::{CtrNand, CtrSaveRepo};
use crate::impls::dreamcast::DreamcastMemoryCard;
use crate::impls::gamecube::GameCubeMemoryCard;
use crate::impls::megacd::{MegaCd32xBackupRam, MegaCdBackupRam};
use crate::impls::n64::ControllerPakCard;
use crate::impls::nsw::SwitchNand;
use crate::impls::ps1::PlaystationMemoryCard;
use crate::impls::ps2::Playstation2MemoryCard;
use crate::impls::ps3::Ps3Nand;
use crate::impls::psp::PspMemoryStick;
use crate::impls::saturn::SaturnBackupRam;
use crate::impls::vita::VitaNand;
use crate::impls::wii::nand::WiiNand;
use crate::impls::wiiu::nand::WiiUNand;
use crate::keys::KeyRecord;
use crate::nand::VirtualNand;
use crate::{Error, GitVolumeStorage, SaveRepo, VersionedStorage, VolumeInfo, VolumeStorage};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum StorageKind {
    Nand,
    SaveRepo,
    MemoryCard,
    Battery,
}

impl StorageKind {
    pub const ALL: [Self; 4] = [Self::Nand, Self::SaveRepo, Self::MemoryCard, Self::Battery];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Nand => "nand",
            Self::SaveRepo => "saveRepo",
            Self::MemoryCard => "memoryCard",
            Self::Battery => "battery",
        }
    }
}

impl FromStr for StorageKind {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "nand" => Ok(Self::Nand),
            "saveRepo" => Ok(Self::SaveRepo),
            "memoryCard" => Ok(Self::MemoryCard),
            "battery" => Ok(Self::Battery),
            other => Err(Error::Unsupported(format!(
                "unknown console storage kind `{other}`"
            ))),
        }
    }
}

macro_rules! console_platforms {
    ($mode:ident $($args:expr),+) => {
        console_platforms!(
            @$mode ($($args),+)
            nands [SwitchNand, Ps3Nand, VitaNand, WiiUNand, WiiNand, PspMemoryStick]
            cards [
                DreamcastMemoryCard,
                GameCubeMemoryCard,
                ControllerPakCard,
                MegaCdBackupRam,
                MegaCd32xBackupRam,
                PlaystationMemoryCard,
                Playstation2MemoryCard,
                SaturnBackupRam
            ]
        )
    };
    (@prepare ($repo:expr,$package:expr) nands [$($nand:ident),+] cards [$($card:ident),+]) => {{
        let card=$repo.into_any();
        $(
            if let Ok(card)=card.clone().downcast::<$card>() {
                let primary=vec![crate::savegame::SaveGameSink::infer_save_depot(&*card,$package)];
                return Ok(Self::Saves {card,primary});
            }
        )+
        Err(std::io::Error::other("unsupported memory card"))
    }};
    (@keys ($path:expr) nands [$($nand:ident),+] cards [$($card:ident),+]) => {{
        $(
            if let Some(records) = $nand::read_key_file($path)? {
                return Ok(Some(($nand::PLATFORM, records)));
            }
        )+
        Ok(CtrNand::read_key_file($path)?.map(|records| (CtrNand::PLATFORM, records)))
    }};
    (@device ($platform:expr) nands [$($nand:ident),+] cards [$($card:ident),+]) => {
        match $platform {
            $($nand::PLATFORM => Some(($nand::DEFAULT_DEVICE, StorageKind::Nand)),)+
            $($card::PLATFORM => Some(($card::DEFAULT_DEVICE, StorageKind::MemoryCard)),)+
            platform if CtrNand::supports(platform) => Some((CtrNand::DEFAULT_DEVICE, StorageKind::Nand)),
            _ => None,
        }
    };
    (@supports ($kind:expr, $platform:expr) nands [$($nand:ident),+] cards [$($card:ident),+]) => {
        match $kind {
            StorageKind::Nand | StorageKind::SaveRepo => {
                matches!($platform, $($nand::PLATFORM)|+ | CtrNand::PLATFORM | CtrNand::NEW_PLATFORM)
            }
            StorageKind::MemoryCard => matches!($platform, $($card::PLATFORM)|+ | WiiNand::PLATFORM),
            StorageKind::Battery => BatterySaveRepo::supports($platform),
        }
    };
    (@create ($kind:expr, $platform:expr, $storage:expr, $id:expr, $label:expr)
        nands [$($nand:ident),+] cards [$($card:ident),+]) => {
        match ($kind, $platform) {
            $((StorageKind::Nand, $nand::PLATFORM) => Ok(Self::Nand(Arc::new(
                $nand::new_empty($storage, $id, $label).await?,
            ))),)+
            $((StorageKind::SaveRepo, $nand::PLATFORM) => Ok(Self::SaveRepo(
                $nand::new_save_repo(VersionedStorage::new($storage)?, $id, $label).await?,
            )),)+
            $((StorageKind::MemoryCard, $card::PLATFORM) => Ok(Self::MemoryCard(Arc::new(
                $card::new_empty(VersionedStorage::new($storage)?, $id, $label).await?,
            ))),)+
            (StorageKind::Nand, platform) if CtrNand::supports(platform) => Ok(Self::Nand(
                Arc::new(CtrNand::create($storage, $id, platform, $label).await?),
            )),
            (StorageKind::SaveRepo, platform) if CtrNand::supports(platform) => Ok(Self::SaveRepo(
                CtrSaveRepo::create(VersionedStorage::new($storage)?, $id, platform, $label).await?,
            )),
            (StorageKind::MemoryCard,WiiNand::PLATFORM)=>Ok(Self::MemoryCard(crate::impls::wii::SdCard::create_default(VersionedStorage::new($storage)?,$id,$label).await?)),
            (StorageKind::Battery, platform) if BatterySaveRepo::supports(platform) => {
                Ok(Self::Battery(
                    BatterySaveRepo::create(VersionedStorage::new($storage)?, $id, platform, $label)
                        .await?,
                ))
            }
            (kind, platform) => Err(Error::Unsupported(format!(
                "no {} layout for `{platform}`",
                kind.as_str()
            ))),
        }
    };
    (@open ($kind:expr, $platform:expr, $storage:expr)
        nands [$($nand:ident),+] cards [$($card:ident),+]) => {
        match ($kind, $platform) {
            $((StorageKind::Nand, $nand::PLATFORM) => {
                Ok(Self::Nand(Arc::new($nand::open($storage).await?)))
            })+
            $((StorageKind::SaveRepo, $nand::PLATFORM) => Ok(Self::SaveRepo(
                $nand::open_save_repo(VersionedStorage::new($storage)?).await?,
            )),)+
            $((StorageKind::MemoryCard, $card::PLATFORM) => Ok(Self::MemoryCard(Arc::new(
                $card::open(VersionedStorage::new($storage)?).await?,
            ))),)+
            (StorageKind::Nand, platform) if CtrNand::supports(platform) => {
                Ok(Self::Nand(Arc::new(CtrNand::open($storage).await?)))
            }
            (StorageKind::SaveRepo, platform) if CtrNand::supports(platform) => Ok(Self::SaveRepo(
                CtrNand::open_save_repo(VersionedStorage::new($storage)?).await?,
            )),
            (StorageKind::MemoryCard,WiiNand::PLATFORM)=>Ok(Self::MemoryCard(crate::impls::wii::SdCard::open(VersionedStorage::new($storage)?).await?)),
            (StorageKind::Battery, platform) if BatterySaveRepo::supports(platform) => Ok(
                Self::Battery(BatterySaveRepo::open(VersionedStorage::new($storage)?).await?),
            ),
            (kind, platform) => Err(Error::Unsupported(format!(
                "no {} layout for `{platform}`",
                kind.as_str()
            ))),
        }
    };
}

pub enum PreparedCard {
    Saves {
        card: Arc<dyn crate::MemoryCard>,
        primary: Vec<crate::savegame::SaveDepotId>,
    },
    Filesystem(Arc<crate::savegame::sdcard::CardSession>),
}

impl PreparedCard {
    pub fn prepare(
        repo: Arc<dyn SaveRepo>,
        package: Option<&crate::savegame::Package>,
        state: std::path::PathBuf,
        layers: &[crate::nand::ModLayer],
    ) -> std::io::Result<Self> {
        if repo.clone().into_any().is::<crate::impls::wii::SdCard>() {
            let session = crate::savegame::sdcard::CardSession::prepare(repo, state, layers)?;
            return Ok(Self::Filesystem(Arc::new(session)));
        }
        if !layers.is_empty() {
            return Err(std::io::Error::other(
                "memory card does not support filesystem layers",
            ));
        }
        let package = package
            .filter(|p| p.serial().is_some())
            .ok_or_else(|| std::io::Error::other("memory card requires a product ID"))?;
        console_platforms!(prepare repo,package)
    }

    pub fn directory(&self) -> Option<(&Arc<tempfile::TempDir>, u64)> {
        match self {
            Self::Filesystem(session) => Some((&session.tree, session.capacity)),
            Self::Saves { .. } => None,
        }
    }
}

pub enum ConsoleStorage {
    Nand(Arc<dyn VirtualNand>),
    SaveRepo(Arc<dyn SaveRepo>),
    MemoryCard(Arc<dyn SaveRepo>),
    Battery(Arc<dyn SaveRepo>),
}

impl ConsoleStorage {
    pub fn read_key_file(path: &Path) -> Result<Option<(&'static str, Vec<KeyRecord>)>, Error> {
        console_platforms!(keys path)
    }

    /// The consolespec storage device a platform's default volume is mounted as, and
    /// that volume's kind. A NAND device also carries the platform's save repository.
    pub fn default_device(platform: &str) -> Option<(&'static str, StorageKind)> {
        console_platforms!(device platform)
    }

    pub fn device_for(platform: &str, kind: StorageKind) -> Option<&'static str> {
        if kind == StorageKind::MemoryCard && platform == WiiNand::PLATFORM {
            return Some(crate::impls::wii::SdCard::DEFAULT_DEVICE);
        }
        Self::default_device(platform).map(|(name, _)| name)
    }

    pub fn supports(kind: StorageKind, platform: &str) -> bool {
        console_platforms!(supports kind, platform)
    }

    pub async fn create(
        kind: StorageKind,
        platform: &str,
        storage: GitVolumeStorage,
        id: Uuid,
        label: Option<String>,
    ) -> Result<Self, Error> {
        console_platforms!(create kind, platform, storage, id, label)
    }

    pub async fn open(kind: StorageKind, storage: GitVolumeStorage) -> Result<Self, Error> {
        let metadata = storage.require_volumeinfo().await?;
        console_platforms!(open kind, metadata.platform.as_str(), storage)
    }

    pub fn as_nand(&self) -> Option<Arc<dyn VirtualNand>> {
        match self {
            Self::Nand(nand) => Some(nand.clone()),
            _ => None,
        }
    }

    pub fn save_repo(&self) -> Option<&Arc<dyn SaveRepo>> {
        match self {
            Self::Nand(_) => None,
            Self::SaveRepo(repo) | Self::MemoryCard(repo) | Self::Battery(repo) => Some(repo),
        }
    }

    pub fn downcast<T: SaveRepo + 'static>(&self) -> Option<Arc<T>> {
        Arc::clone(self.save_repo()?).into_any().downcast().ok()
    }

    pub const fn kind(&self) -> StorageKind {
        match self {
            Self::Nand(_) => StorageKind::Nand,
            Self::SaveRepo(_) => StorageKind::SaveRepo,
            Self::MemoryCard(_) => StorageKind::MemoryCard,
            Self::Battery(_) => StorageKind::Battery,
        }
    }

    pub async fn metadata(&self) -> Result<VolumeInfo, Error> {
        match self {
            Self::Nand(nand) => nand.metadata().await,
            Self::SaveRepo(repo) | Self::MemoryCard(repo) | Self::Battery(repo) => {
                repo.require_volumeinfo().await
            }
        }
    }

    pub async fn set_label(&self, label: Option<&str>) -> Result<(), Error> {
        match self {
            Self::Nand(nand) => nand.set_label(label).await,
            Self::SaveRepo(repo) | Self::MemoryCard(repo) | Self::Battery(repo) => {
                VolumeStorage::set_label(&**repo, label).await
            }
        }
    }
}
