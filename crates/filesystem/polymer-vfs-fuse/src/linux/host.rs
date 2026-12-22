use super::filesystem::PolymerFuse;
use fuser::{BackgroundSession, Config, MountOption};
use polymer_vfs::{
    FilesystemEndpoint, FilesystemHost, MountedFilesystem, PreparedFilesystem, VfsPathBuf,
    VfsResult,
};
use std::{path::PathBuf, sync::Arc};

#[derive(Clone, Copy, Debug, Default)]
pub struct FuseFilesystemHost;

struct FuseMount {
    session: Option<BackgroundSession>,
    root: PathBuf,
}

impl Drop for FuseMount {
    fn drop(&mut self) {
        if let Some(session) = self.session.take()
            && let Err(error) = session.umount_and_join()
        {
            tracing::warn!(%error, root = %self.root.display(), "failed to unmount FUSE filesystem");
            return;
        }
        let _ = std::fs::remove_dir(&self.root);
    }
}

impl FilesystemHost for FuseFilesystemHost {
    fn supported(&self) -> bool {
        std::path::Path::new("/dev/fuse").exists()
    }

    fn mount(
        &self,
        endpoint: FilesystemEndpoint,
        filesystem: Arc<PreparedFilesystem>,
    ) -> VfsResult<MountedFilesystem> {
        filesystem.mount_with(endpoint, |endpoint| {
            let root = PathBuf::from(endpoint.project(VfsPathBuf::root().as_path()));
            std::fs::create_dir_all(&root)?;
            let mut config = Config::default();
            config.mount_options = vec![
                MountOption::FSName("polymer".to_owned()),
                MountOption::Subtype("polymer".to_owned()),
                MountOption::DefaultPermissions,
                MountOption::AutoUnmount,
                MountOption::NoDev,
                MountOption::NoSuid,
            ];
            config.n_threads = std::thread::available_parallelism().ok().map(usize::from);
            config.clone_fd = true;
            let mut session =
                fuser::spawn_mount(PolymerFuse::new(filesystem.clone()), &root, &config);
            if let Err(error) = session.as_ref()
                && error.kind() == std::io::ErrorKind::InvalidInput
            {
                tracing::warn!(%error, "mounting without auto unmount");
                config
                    .mount_options
                    .retain(|option| *option != MountOption::AutoUnmount);
                session = fuser::spawn_mount(PolymerFuse::new(filesystem.clone()), &root, &config);
            }
            match session {
                Ok(session) => Ok(FuseMount {
                    session: Some(session),
                    root,
                }),
                Err(error) => {
                    let _ = std::fs::remove_dir(&root);
                    Err(error)
                }
            }
        })
    }
}
