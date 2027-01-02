//! Platform-neutral filesystem composition for emulator launches.
//!
//! This crate deliberately contains no FUSE or WinFSP integration. It defines
//! the namespace, permissions, resource lifecycle, and backend contracts used
//! by those adapters and by emulator plugins.

mod backends;
mod error;
mod host;
mod path;
mod plan;
mod resource;
mod traits;

#[cfg(target_os = "linux")]
pub use backends::AppImageVolumeFactory;
pub use backends::{
    AsarVolumeFactory, BatteryStorageFactory, ChannelVolume, HostDirectoryFactory, HostFileFactory,
    ManifestVolume, MemoryCardFileFactory, MemoryCardStorageFactory, MemoryFileFactory,
    NandVolumeFactory, OverlayFactory, PackageDirectoryFactory, PatchedFileFactory,
    TempDirectoryFactory,
};
pub use error::{VfsError, VfsResult};
pub use host::{
    FilesystemEndpoint, FilesystemHost, MountedFilesystem, PreparedFilesystemLaunch,
    UnsupportedFilesystemHost,
};
pub(crate) use path::Native;
pub use path::{PathStr, VfsComponent, VfsPath, VfsPathBuf, VfsPathUnit, VfsStr};
pub use plan::{
    Binding, BindingKind, BindingSpec, CompiledFilesystem, FilesystemPlan, StorageCodec,
};
pub use polymer_consolestorage::Permissions;
pub use resource::{
    ApplicationBundle, ExclusiveResourceKey, FinalizationReason, ManagedResourceLease,
    MaterializationScope, Materialized, PreparedFilesystem, Resource, ResourceFactory,
    ResourceFinalizer, ResourceLease, ResourceOrigin,
};
pub use traits::{
    AdoptHandle, CreateOptions, DirectoryEntry, DirectoryIterator, DirectoryNode, FileKind,
    FileNode, Metadata, MetadataChanges, Node, OpenFile, OpenOptions, RemoveKind, StorageMount,
    Timestamp, Timestamps, Volume,
};
