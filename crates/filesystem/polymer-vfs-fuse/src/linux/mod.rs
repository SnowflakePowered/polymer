mod filesystem;
mod host;
mod inodes;

pub use host::FuseFilesystemHost;

use fuser::Errno;
use polymer_vfs::{VfsError, VfsResult};

trait OrErrno<T> {
    fn or_errno(self) -> Result<T, Errno>;
}

impl<T> OrErrno<T> for VfsResult<T> {
    fn or_errno(self) -> Result<T, Errno> {
        self.map_err(|error| match error {
            VfsError::InvalidPath { .. } | VfsError::InvalidPermissions(_) => Errno::EINVAL,
            VfsError::PermissionDenied(_) | VfsError::AuthorityExceeded { .. } => Errno::EACCES,
            VfsError::NotFound(_) => Errno::ENOENT,
            VfsError::AlreadyExists(_)
            | VfsError::BindingBelowFile(_)
            | VfsError::DuplicateBinding(_)
            | VfsError::NameCollision(_) => Errno::EEXIST,
            VfsError::NotDirectory(_) => Errno::ENOTDIR,
            VfsError::IsDirectory(_) => Errno::EISDIR,
            VfsError::DirectoryNotEmpty(_) => Errno::ENOTEMPTY,
            VfsError::CrossDevice => Errno::EXDEV,
            VfsError::StaleNode => Errno::from_i32(libc::ESTALE),
            VfsError::Asar(_) => Errno::EIO,
            VfsError::Io(error) => error.into(),
            VfsError::Unsupported(_) => Errno::EPERM,
        })
    }
}
