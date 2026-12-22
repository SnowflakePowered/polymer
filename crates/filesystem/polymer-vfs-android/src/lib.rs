//! Android host for the guest filesystem. Android apps cannot mount, so the
//! shared server listens on a Unix socket beside an empty endpoint directory,
//! and the guest's import hooks route paths under that directory to it.
#![cfg(target_os = "android")]

mod proxy;

use polymer_vfs::{
    FilesystemEndpoint, FilesystemHost, MountedFilesystem, PreparedFilesystem, VfsPathBuf,
    VfsResult,
};
use polymer_vfs_server::UnixServer;
use proxy::ProxyFiles;
use std::{path::PathBuf, sync::Arc};

pub struct AndroidFilesystemHost;

struct AndroidMount {
    root: PathBuf,
    _server: UnixServer,
}

impl AndroidFilesystemHost {
    /// The endpoint's root directory, whose subpaths the guest routes to the server.
    pub fn root(endpoint: &FilesystemEndpoint) -> PathBuf {
        PathBuf::from(endpoint.project(VfsPathBuf::root().as_path()))
            .components()
            .collect()
    }

    /// The server's socket, beside the endpoint directory.
    pub fn socket(endpoint: &FilesystemEndpoint) -> PathBuf {
        let mut socket = Self::root(endpoint).into_os_string();
        socket.push(".sock");
        PathBuf::from(socket)
    }
}

impl FilesystemHost for AndroidFilesystemHost {
    fn supported(&self) -> bool {
        true
    }

    fn mount(
        &self,
        endpoint: FilesystemEndpoint,
        filesystem: Arc<PreparedFilesystem>,
    ) -> VfsResult<MountedFilesystem> {
        let served = filesystem.clone();
        filesystem.mount_with(endpoint, |endpoint| {
            let root = Self::root(endpoint);
            std::fs::create_dir_all(&root)?;
            match UnixServer::start(Self::socket(endpoint), served, Arc::new(ProxyFiles)) {
                Ok(server) => Ok(AndroidMount {
                    root,
                    _server: server,
                }),
                Err(error) => {
                    let _ = std::fs::remove_dir(&root);
                    Err(error)
                }
            }
        })
    }
}

impl Drop for AndroidMount {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(&self.root);
    }
}
