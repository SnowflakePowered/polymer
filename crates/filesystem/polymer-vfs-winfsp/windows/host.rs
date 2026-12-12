use super::{ALLOCATION_UNIT, context::PolymerFileSystem, host_error};
use polymer_vfs::{
    FilesystemEndpoint, FilesystemHost, MountedFilesystem, PreparedFilesystem, VfsError,
    VfsPathBuf, VfsResult,
};
use std::sync::Arc;
use winfsp::host::{FileSystemHost as NativeFileSystemHost, VolumeParams};

#[derive(Clone, Copy, Debug, Default)]
pub struct WinFspFilesystemHost {
    dispatcher_threads: u32,
}

impl WinFspFilesystemHost {
    pub const fn with_dispatcher_threads(dispatcher_threads: u32) -> Self {
        Self { dispatcher_threads }
    }
}

impl FilesystemHost for WinFspFilesystemHost {
    fn supported(&self) -> bool {
        winfsp::winfsp_init().is_ok()
    }

    fn allocate_endpoint(&self) -> FilesystemEndpoint {
        FilesystemEndpoint::random()
    }

    fn mount(
        &self,
        endpoint: FilesystemEndpoint,
        filesystem: Arc<PreparedFilesystem>,
    ) -> VfsResult<MountedFilesystem> {
        winfsp::winfsp_init().map_err(|error| host_error("load runtime", error))?;
        filesystem.mount_with(endpoint, |endpoint| {
            let context = PolymerFileSystem::new(filesystem.clone())
                .map_err(|error| host_error("build security descriptor", error))?;
            let root = endpoint.project(VfsPathBuf::root().as_path());
            let prefix = root.strip_prefix('\\').ok_or_else(|| {
                VfsError::Unsupported(format!("invalid WinFSP endpoint '{root}'"))
            })?;
            let mut parameters = VolumeParams::new();
            parameters
                .prefix(prefix)
                .filesystem_name("Polymer")
                .sector_size(ALLOCATION_UNIT as u16)
                .sectors_per_allocation_unit(1)
                .max_component_length(255)
                .volume_creation_time(context.created_at)
                .volume_serial_number(endpoint_serial(&root))
                .file_info_timeout(u32::MAX)
                .case_sensitive_search(false)
                .case_preserved_names(true)
                .unicode_on_disk(true)
                .persistent_acls(false)
                .read_only_volume(false)
                .allow_open_in_kernel_mode(true)
                .flush_and_purge_on_cleanup(true)
                .post_disposition_only_when_necessary(true)
                .supports_posix_unlink_rename(true);
            let mut host: NativeFileSystemHost<PolymerFileSystem> =
                NativeFileSystemHost::new(parameters, context)
                    .map_err(|error| host_error("create filesystem", error))?;
            host.start_with_threads(self.dispatcher_threads)
                .map_err(|error| host_error("start dispatcher", error))?;
            Ok::<_, VfsError>(host)
        })
    }
}

fn endpoint_serial(endpoint: &str) -> u32 {
    endpoint.encode_utf16().fold(0x811c_9dc5, |hash, unit| {
        (hash ^ u32::from(unit)).wrapping_mul(0x0100_0193)
    })
}
