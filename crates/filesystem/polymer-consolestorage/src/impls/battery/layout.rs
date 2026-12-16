use std::fmt;
use std::sync::Arc;

use super::clock::{ClockBoard, Mbc3Clock, S3511A_FOOTER, S3511aClock};
use super::{ARES_RTC_FILE, BatterySaveRepo, RTC_FILE, SAVE_FILE};
use crate::storage::MountableOverlay;
use crate::{BoxFuture, Error, InstallResult, MemoryStorage, MountableStorage};

#[derive(Clone, Copy)]
pub(crate) enum BatteryLayout {
    AresRtc(ClockBoard),
    MgbaGba,
}

impl BatteryLayout {
    pub(crate) fn parse(format: &str, platform: &str) -> Result<Self, Error> {
        let board = ClockBoard::of(platform);
        match (format, board) {
            ("ares-rtc", board) => Ok(Self::AresRtc(board)),
            ("mgba-gba", ClockBoard::GameBoyAdvance) => Ok(Self::MgbaGba),
            _ => Err(Error::Unsupported(format!(
                "{platform} battery saves do not support the '{format}' format"
            ))),
        }
    }

    pub(crate) fn build(self, repo: &BatterySaveRepo) -> Result<Vec<u8>, Error> {
        let rtc = repo.read_part(RTC_FILE)?;
        match self {
            Self::AresRtc(board) => {
                let converted = match board {
                    ClockBoard::GameBoy => rtc.as_deref().and_then(Mbc3Clock::to_ares),
                    ClockBoard::GameBoyAdvance => rtc.filter(|rtc| S3511aClock::valid(rtc)),
                    ClockBoard::Other => None,
                };
                match converted {
                    Some(bytes) => Ok(bytes),
                    None => Ok(repo.read_part(ARES_RTC_FILE)?.unwrap_or_default()),
                }
            }
            Self::MgbaGba => {
                let mut save = repo.read_part(SAVE_FILE)?.unwrap_or_default();
                if let Some(footer) = rtc.as_deref().and_then(S3511aClock::footer) {
                    save.extend_from_slice(footer);
                }
                Ok(save)
            }
        }
    }

    pub(crate) fn split(self, repo: &BatterySaveRepo, bytes: &[u8]) -> Result<(), Error> {
        let _pass = repo.root.hold_writes();
        match self {
            Self::AresRtc(board) => Self::split_ares_rtc(repo, board, bytes),
            Self::MgbaGba => {
                let footer_at =
                    (bytes.len() % 256 == S3511A_FOOTER).then(|| bytes.len() - S3511A_FOOTER);
                let (save, footer) = bytes.split_at(footer_at.unwrap_or(bytes.len()));
                repo.root.write_if_changed(SAVE_FILE, save)?;
                let previous = repo.read_part(RTC_FILE)?;
                match S3511aClock::from_footer(footer, previous.as_deref()) {
                    Some(clock) => repo.root.write_if_changed(RTC_FILE, &clock),
                    None => Ok(()),
                }
            }
        }
    }

    fn split_ares_rtc(
        repo: &BatterySaveRepo,
        board: ClockBoard,
        bytes: &[u8],
    ) -> Result<(), Error> {
        if bytes.is_empty() {
            return Ok(());
        }
        if board.ares_clock_size() != Some(bytes.len()) {
            return repo.root.write_if_changed(ARES_RTC_FILE, bytes);
        }
        let canonical = match board {
            ClockBoard::GameBoy => Mbc3Clock::from_ares(bytes),
            _ => S3511aClock::valid(bytes).then(|| bytes.to_vec()),
        };
        match canonical {
            Some(clock) => repo.root.write_if_changed(RTC_FILE, &clock),
            None => Ok(()),
        }
    }
}

pub(crate) struct BatteryLayoutStorage {
    repo: Arc<BatterySaveRepo>,
    layout: BatteryLayout,
    storage: MemoryStorage,
}

impl BatteryLayoutStorage {
    pub(crate) fn new(repo: Arc<BatterySaveRepo>, layout: BatteryLayout) -> Result<Self, Error> {
        let bytes = layout.build(&repo)?;
        Ok(Self {
            repo,
            layout,
            storage: MemoryStorage::file(bytes, true),
        })
    }
}

impl crate::ReconciliableStorage for BatteryLayoutStorage {
    fn reconcile(&self) -> Result<(), Error> {
        self.layout.split(&self.repo, &self.storage.read("")?)
    }

    fn filter(_path: &str) -> bool {
        true
    }
}

impl fmt::Debug for BatteryLayoutStorage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BatteryLayoutStorage")
            .finish_non_exhaustive()
    }
}

impl MountableOverlay for BatteryLayoutStorage {
    fn inner(&self) -> &dyn MountableStorage {
        &self.storage
    }

    fn create_dir_all(&self, _path: &str) -> Result<(), Error> {
        Err(Error::Unsupported(
            "a battery save layout is a file".to_owned(),
        ))
    }

    fn install_file<'a>(
        &'a self,
        _source: Box<dyn tokio::io::AsyncRead + Send + Unpin>,
        _dest: &str,
    ) -> BoxFuture<'a, Result<InstallResult, Error>> {
        Box::pin(async {
            Err(Error::Unsupported(
                "files cannot be installed inside a battery save layout".to_owned(),
            ))
        })
    }

    fn rename(&self, _from: &str, _to: &str) -> Result<(), Error> {
        Err(Error::Unsupported(
            "a battery save layout has one fixed entry".to_owned(),
        ))
    }
}
