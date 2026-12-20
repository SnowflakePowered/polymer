#[cfg(target_os = "linux")]
mod appimage;
mod archive;
mod battery;
mod channel;
mod host;
mod memory;
mod memorycard;
mod nand;
mod storage;

#[cfg(target_os = "linux")]
pub use appimage::AppImageVolumeFactory;
pub use archive::AsarVolumeFactory;
pub use battery::BatteryStorageFactory;
pub use channel::ChannelVolume;
pub use host::{
    HostDirectoryFactory, HostFileFactory, PackageDirectoryFactory, TempDirectoryFactory,
};
pub(crate) use memory::MemoryFile;
pub use memory::MemoryFileFactory;
pub use memorycard::{MemoryCardFileFactory, MemoryCardStorageFactory};
pub use nand::NandVolumeFactory;
