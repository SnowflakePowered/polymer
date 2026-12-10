mod context;
mod host;
mod security;

pub use host::WinFspFilesystemHost;

use polymer_vfs::{FileKind, Metadata, VfsError, VfsPathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::{
    Foundation::{
        STATUS_ACCESS_DENIED, STATUS_DIRECTORY_NOT_EMPTY, STATUS_FILE_CORRUPT_ERROR,
        STATUS_FILE_INVALID, STATUS_FILE_IS_A_DIRECTORY, STATUS_INVALID_DEVICE_REQUEST,
        STATUS_NOT_A_DIRECTORY, STATUS_NOT_SAME_DEVICE, STATUS_OBJECT_NAME_COLLISION,
        STATUS_OBJECT_NAME_INVALID, STATUS_OBJECT_NAME_NOT_FOUND,
    },
    Storage::FileSystem::{
        FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_READONLY,
        FILE_ATTRIBUTE_SPARSE_FILE,
    },
};
use winfsp::{FspError, U16CStr, filesystem::FileInfo};

pub(super) const FILE_DIRECTORY_FILE: u32 = 0x0000_0001;
pub(super) const FILE_NON_DIRECTORY_FILE: u32 = 0x0000_0040;
pub(super) const FILE_READ_DATA: u32 = 0x0000_0001;
pub(super) const FILE_WRITE_DATA: u32 = 0x0000_0002;
pub(super) const FILE_APPEND_DATA: u32 = 0x0000_0004;
pub(super) const FILE_EXECUTE: u32 = 0x0000_0020;
pub(super) const ALLOCATION_UNIT: u64 = 4096;
pub(super) const VOLUME_SIZE: u64 = 1 << 40;

pub(super) fn vfs_path(file_name: &U16CStr) -> winfsp::Result<VfsPathBuf> {
    let mut units = file_name.as_slice().to_vec();
    if units.is_empty() {
        units.push(b'/' as u16);
    }
    for unit in &mut units {
        if *unit == b'\\' as u16 {
            *unit = b'/' as u16;
        }
    }
    VfsPathBuf::from_units(units).map_err(map_vfs_error)
}

pub(super) fn to_file_info(metadata: &Metadata, path: &VfsPathBuf, timestamp: u64) -> FileInfo {
    FileInfo {
        file_attributes: file_attributes(metadata),
        reparse_tag: 0,
        allocation_size: metadata.len.div_ceil(ALLOCATION_UNIT) * ALLOCATION_UNIT,
        file_size: metadata.len,
        creation_time: timestamp,
        last_access_time: timestamp,
        last_write_time: timestamp,
        change_time: timestamp,
        index_number: path_index(path),
        hard_links: 0,
        ea_size: 0,
    }
}

pub(super) fn file_attributes(metadata: &Metadata) -> u32 {
    let mut attributes = match metadata.kind {
        FileKind::File => FILE_ATTRIBUTE_ARCHIVE.0,
        FileKind::Directory => FILE_ATTRIBUTE_DIRECTORY.0,
    };
    if metadata.readonly {
        attributes |= FILE_ATTRIBUTE_READONLY.0;
    }
    if metadata.sparse {
        attributes |= FILE_ATTRIBUTE_SPARSE_FILE.0;
    }
    attributes
}

fn path_index(path: &VfsPathBuf) -> u64 {
    path.as_slice()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325, |hash, unit| {
            (hash ^ u64::from(*unit)).wrapping_mul(0x1000_0000_01b3)
        })
}

pub(super) fn map_vfs_error(error: VfsError) -> FspError {
    match error {
        VfsError::InvalidPath { .. } | VfsError::InvalidPermissions(_) => {
            STATUS_OBJECT_NAME_INVALID.into()
        }
        VfsError::PermissionDenied(_) | VfsError::AuthorityExceeded { .. } => {
            STATUS_ACCESS_DENIED.into()
        }
        VfsError::NotFound(_) => STATUS_OBJECT_NAME_NOT_FOUND.into(),
        VfsError::AlreadyExists(_)
        | VfsError::BindingBelowFile(_)
        | VfsError::DuplicateBinding(_)
        | VfsError::NameCollision(_) => STATUS_OBJECT_NAME_COLLISION.into(),
        VfsError::NotDirectory(_) => STATUS_NOT_A_DIRECTORY.into(),
        VfsError::IsDirectory(_) => STATUS_FILE_IS_A_DIRECTORY.into(),
        VfsError::DirectoryNotEmpty(_) => STATUS_DIRECTORY_NOT_EMPTY.into(),
        VfsError::CrossDevice => STATUS_NOT_SAME_DEVICE.into(),
        VfsError::StaleNode => STATUS_FILE_INVALID.into(),
        VfsError::Asar(_) => STATUS_FILE_CORRUPT_ERROR.into(),
        VfsError::Io(error) => error.into(),
        VfsError::Unsupported(_) => STATUS_INVALID_DEVICE_REQUEST.into(),
    }
}

pub(super) fn host_error(operation: &str, error: impl std::fmt::Debug) -> VfsError {
    VfsError::Unsupported(format!("WinFSP failed to {operation}: {error:?}"))
}

pub(super) fn system_time_filetime() -> u64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    now.as_secs() * 10_000_000 + u64::from(now.subsec_nanos()) / 100 + 116_444_736_000_000_000
}
