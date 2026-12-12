use super::{
    FILE_APPEND_DATA, FILE_DIRECTORY_FILE, FILE_EXECUTE, FILE_NON_DIRECTORY_FILE, FILE_READ_DATA,
    FILE_WRITE_DATA, VOLUME_SIZE, file_attributes, map_vfs_error, security::SecurityDescriptor,
    system_time_filetime, to_file_info, vfs_path,
};
use dashmap::DashMap;
use parking_lot::RwLock;
use polymer_vfs::{
    CreateOptions, FileKind, Metadata, MetadataChanges, OpenFile, OpenOptions, Permissions,
    PreparedFilesystem, RemoveKind, VfsPathBuf, VfsPathUnit,
};
use std::{
    ffi::c_void,
    sync::{Arc, OnceLock, Weak},
};
use windows::Win32::{
    Foundation::{
        STATUS_ACCESS_DENIED, STATUS_END_OF_FILE, STATUS_FILE_IS_A_DIRECTORY,
        STATUS_INVALID_DEVICE_REQUEST, STATUS_NOT_A_DIRECTORY,
    },
    Storage::FileSystem::{FILE_ATTRIBUTE_READONLY, INVALID_FILE_ATTRIBUTES},
};
use winfsp::{
    U16CStr,
    constants::FspCleanupFlags,
    filesystem::{
        DirBuffer, DirInfo, DirMarker, FileInfo, FileSecurity, FileSystemContext, OpenFileInfo,
        VolumeInfo, WideNameInfo,
    },
};

pub(super) struct PolymerFileSystem {
    filesystem: Arc<PreparedFilesystem>,
    security: SecurityDescriptor,
    pub(super) created_at: u64,
    paths: DashMap<Vec<Vec<VfsPathUnit>>, Weak<RwLock<VfsPathBuf>>>,
}

pub(super) struct PolymerFileContext {
    path: Arc<RwLock<VfsPathBuf>>,
    kind: FileKind,
    metadata: RwLock<Metadata>,
    file: RwLock<Option<Box<dyn OpenFile>>>,
    directory_buffer: OnceLock<DirBuffer>,
    can_write: bool,
}

struct ListedEntry {
    name: Vec<u16>,
    path: VfsPathBuf,
    metadata: Metadata,
}

impl PolymerFileSystem {
    pub(super) fn new(filesystem: Arc<PreparedFilesystem>) -> winfsp::Result<Self> {
        Ok(Self {
            filesystem,
            security: SecurityDescriptor::full_access()?,
            created_at: system_time_filetime(),
            paths: DashMap::new(),
        })
    }

    fn move_paths(&self, source: &VfsPathBuf, target: &VfsPathBuf) -> winfsp::Result<()> {
        let from = source.normalized_components().map_err(map_vfs_error)?;
        let to = target.normalized_components().map_err(map_vfs_error)?;
        let moved = self
            .paths
            .iter()
            .filter(|entry| entry.key().starts_with(&from))
            .map(|entry| entry.key().clone())
            .collect::<Vec<_>>();
        for key in moved {
            let Some((key, shared)) = self.paths.remove(&key) else {
                continue;
            };
            let Some(shared) = shared.upgrade() else {
                continue;
            };
            let mut path = shared.write();
            let mut units = target.as_slice().to_vec();
            for component in path.components().skip(from.len()) {
                units.push(b'/' as u16);
                units.extend_from_slice(component.as_slice());
            }
            *path = VfsPathBuf::from_units(units).map_err(map_vfs_error)?;
            let renamed = [to.as_slice(), &key[from.len()..]].concat();
            self.paths.insert(renamed, Arc::downgrade(&shared));
        }
        Ok(())
    }

    fn open_path(
        &self,
        path: VfsPathBuf,
        create_options: u32,
        granted_access: u32,
    ) -> winfsp::Result<PolymerFileContext> {
        let can_read = granted_access & (FILE_READ_DATA | FILE_EXECUTE) != 0;
        let can_write = granted_access & (FILE_WRITE_DATA | FILE_APPEND_DATA) != 0;
        let (metadata, file, permissions) = self
            .filesystem
            .open_with_metadata(
                &path,
                OpenOptions {
                    read: can_read,
                    write: can_write,
                    truncate: false,
                },
            )
            .map_err(map_vfs_error)?;
        if create_options & FILE_DIRECTORY_FILE != 0 && metadata.kind != FileKind::Directory {
            return Err(STATUS_NOT_A_DIRECTORY.into());
        }
        if create_options & FILE_NON_DIRECTORY_FILE != 0 && metadata.kind == FileKind::Directory {
            return Err(STATUS_FILE_IS_A_DIRECTORY.into());
        }
        if permissions.contains(Permissions::FLUSH) {
            unsafe {
                self.with_operation_response(|response| {
                    response.Rsp.Create.Opened.set_DisableCache(1)
                });
            }
        }
        let key = path.normalized_components().map_err(map_vfs_error)?;
        let mut entry = self.paths.entry(key).or_default();
        let path = entry.upgrade().unwrap_or_else(|| {
            let shared = Arc::new(RwLock::new(path));
            *entry = Arc::downgrade(&shared);
            shared
        });
        drop(entry);
        Ok(PolymerFileContext {
            path,
            kind: metadata.kind,
            metadata: RwLock::new(metadata),
            file: RwLock::new(file),
            directory_buffer: OnceLock::new(),
            can_write,
        })
    }

    fn set_readonly(&self, context: &PolymerFileContext, readonly: bool) -> winfsp::Result<()> {
        self.filesystem
            .set_metadata(
                &context.path.read(),
                MetadataChanges {
                    len: None,
                    readonly: Some(readonly),
                },
            )
            .map_err(map_vfs_error)?;
        context.metadata.write().readonly = readonly;
        Ok(())
    }

    fn context_metadata(&self, context: &PolymerFileContext) -> winfsp::Result<Metadata> {
        match context.kind {
            FileKind::File => self.with_file(context, |file| file.metadata()),
            FileKind::Directory => Ok(context.metadata.read().clone()),
        }
    }

    fn with_file<T>(
        &self,
        context: &PolymerFileContext,
        operation: impl FnOnce(&dyn OpenFile) -> polymer_vfs::VfsResult<T>,
    ) -> winfsp::Result<T> {
        if context.kind != FileKind::File {
            return Err(STATUS_FILE_IS_A_DIRECTORY.into());
        }
        let file = context.file.upgradable_read();
        let file = match file.as_deref() {
            Some(_) => parking_lot::RwLockUpgradableReadGuard::downgrade(file),
            None => {
                let mut file = parking_lot::RwLockUpgradableReadGuard::upgrade(file);
                let reopened = self
                    .filesystem
                    .open(
                        &context.path.read(),
                        OpenOptions {
                            read: true,
                            write: context.can_write,
                            truncate: false,
                        },
                    )
                    .map_err(map_vfs_error)?;
                *file = Some(reopened);
                parking_lot::RwLockWriteGuard::downgrade(file)
            }
        };
        operation(file.as_deref().expect("file contexts hold an open file")).map_err(map_vfs_error)
    }

    fn context_file_info(&self, context: &PolymerFileContext) -> winfsp::Result<FileInfo> {
        let metadata = self.context_metadata(context)?;
        Ok(to_file_info(
            &metadata,
            &context.path.read(),
            self.created_at,
        ))
    }

    fn directory_entries(&self, path: &VfsPathBuf) -> winfsp::Result<Vec<ListedEntry>> {
        let current = self.filesystem.metadata(path).map_err(map_vfs_error)?;
        let parent_path = path.parent().unwrap_or_else(|| path.clone());
        let parent = self
            .filesystem
            .metadata(&parent_path)
            .map_err(map_vfs_error)?;
        let mut entries = vec![
            ListedEntry {
                name: vec![b'.' as u16],
                path: path.clone(),
                metadata: current,
            },
            ListedEntry {
                name: vec![b'.' as u16, b'.' as u16],
                path: parent_path,
                metadata: parent,
            },
        ];
        for entry in self.filesystem.read_dir(path).map_err(map_vfs_error)? {
            let child_path = path.as_path().join(&entry.name);
            entries.push(ListedEntry {
                name: entry.name.as_slice().to_vec(),
                path: child_path,
                metadata: entry.metadata,
            });
        }
        Ok(entries)
    }
}

impl FileSystemContext for PolymerFileSystem {
    type FileContext = PolymerFileContext;

    fn get_security_by_name(
        &self,
        file_name: &U16CStr,
        security_descriptor: Option<&mut [c_void]>,
        _reparse_point_resolver: impl FnOnce(&U16CStr) -> Option<FileSecurity>,
    ) -> winfsp::Result<FileSecurity> {
        let path = vfs_path(file_name)?;
        let metadata = self.filesystem.metadata(&path).map_err(map_vfs_error)?;
        Ok(FileSecurity {
            reparse: false,
            sz_security_descriptor: self.security.copy_to(security_descriptor),
            attributes: file_attributes(&metadata),
        })
    }

    fn open(
        &self,
        file_name: &U16CStr,
        create_options: u32,
        granted_access: u32,
        file_info: &mut OpenFileInfo,
    ) -> winfsp::Result<Self::FileContext> {
        let path = vfs_path(file_name)?;
        let context = self.open_path(path.clone(), create_options, granted_access)?;
        *file_info.as_mut() = self.context_file_info(&context)?;
        file_info.set_normalized_name(file_name.as_slice(), Some(b'\\' as u16));
        Ok(context)
    }

    fn close(&self, context: Self::FileContext) {
        let key = context.path.read().normalized_components();
        drop(context);
        if let Ok(key) = key {
            self.paths
                .remove_if(&key, |_, shared| shared.strong_count() == 0);
        }
    }

    fn create(
        &self,
        file_name: &U16CStr,
        create_options: u32,
        granted_access: u32,
        file_attributes: u32,
        _security_descriptor: Option<&[c_void]>,
        _allocation_size: u64,
        extra_buffer: Option<&[u8]>,
        _extra_buffer_is_reparse_point: bool,
        file_info: &mut OpenFileInfo,
    ) -> winfsp::Result<Self::FileContext> {
        if extra_buffer.is_some_and(|buffer| !buffer.is_empty()) {
            return Err(STATUS_INVALID_DEVICE_REQUEST.into());
        }
        let path = vfs_path(file_name)?;
        let kind = if create_options & FILE_DIRECTORY_FILE != 0 {
            self.filesystem.create_dir(&path).map_err(map_vfs_error)?;
            RemoveKind::Directory
        } else {
            self.filesystem
                .create_file(&path, CreateOptions { exclusive: true })
                .map_err(map_vfs_error)?;
            RemoveKind::File
        };
        let opened = (|| {
            // Open first: setting READONLY before opening would incorrectly reject the
            // write access granted as part of the same create request.
            let context = self.open_path(path.clone(), create_options, granted_access)?;
            if let Some(file) = context.file.read().as_deref() {
                let _ = file.set_sparse();
            }
            if file_attributes & FILE_ATTRIBUTE_READONLY.0 != 0 {
                self.set_readonly(&context, true)?;
            }
            *file_info.as_mut() = self.context_file_info(&context)?;
            file_info.set_normalized_name(file_name.as_slice(), Some(b'\\' as u16));
            Ok(context)
        })();
        if opened.is_err() {
            let _ = self.filesystem.remove(&path, kind);
        }
        opened
    }

    fn cleanup(&self, context: &Self::FileContext, _file_name: Option<&U16CStr>, flags: u32) {
        if let Some(file) = context.file.write().take() {
            let _ = file.flush();
        }
        if FspCleanupFlags::FspCleanupDelete.is_flagged(flags) {
            let path = context.path.read().clone();
            if let Ok(key) = path.normalized_components() {
                self.paths.remove(&key);
            }
            let kind = match context.kind {
                FileKind::File => RemoveKind::File,
                FileKind::Directory => RemoveKind::Directory,
            };
            let _ = self.filesystem.remove(&path, kind);
        }
    }

    fn flush(
        &self,
        context: Option<&Self::FileContext>,
        file_info: &mut FileInfo,
    ) -> winfsp::Result<()> {
        let Some(context) = context else {
            return Ok(());
        };
        if context.kind == FileKind::File {
            self.with_file(context, |file| file.sync())?;
        }
        *file_info = self.context_file_info(context)?;
        Ok(())
    }

    fn get_file_info(
        &self,
        context: &Self::FileContext,
        file_info: &mut FileInfo,
    ) -> winfsp::Result<()> {
        *file_info = self.context_file_info(context)?;
        Ok(())
    }

    fn get_security(
        &self,
        _context: &Self::FileContext,
        security_descriptor: Option<&mut [c_void]>,
    ) -> winfsp::Result<u64> {
        Ok(self.security.copy_to(security_descriptor))
    }

    fn overwrite(
        &self,
        context: &Self::FileContext,
        file_attributes: u32,
        _replace_file_attributes: bool,
        _allocation_size: u64,
        extra_buffer: Option<&[u8]>,
        file_info: &mut FileInfo,
    ) -> winfsp::Result<()> {
        if extra_buffer.is_some_and(|buffer| !buffer.is_empty()) {
            return Err(STATUS_INVALID_DEVICE_REQUEST.into());
        }
        if !context.can_write {
            return Err(STATUS_ACCESS_DENIED.into());
        }
        self.with_file(context, |file| file.truncate(0))?;
        self.set_readonly(context, file_attributes & FILE_ATTRIBUTE_READONLY.0 != 0)?;
        *file_info = self.context_file_info(context)?;
        Ok(())
    }

    fn read_directory(
        &self,
        context: &Self::FileContext,
        _pattern: Option<&U16CStr>,
        marker: DirMarker,
        buffer: &mut [u8],
    ) -> winfsp::Result<u32> {
        if context.kind != FileKind::Directory {
            return Err(STATUS_NOT_A_DIRECTORY.into());
        }
        let directory_buffer = context.directory_buffer.get_or_init(DirBuffer::new);
        match directory_buffer.acquire(marker.is_none(), None) {
            Ok(directory_buffer) => {
                let path = context.path.read();
                for entry in self.directory_entries(&path)? {
                    let mut info = DirInfo::<255>::new();
                    *info.file_info_mut() =
                        to_file_info(&entry.metadata, &entry.path, self.created_at);
                    info.set_name_raw(entry.name.as_slice())?;
                    directory_buffer.write(&mut info)?;
                }
            }
            Err(error) if error.to_ntstatus() == 0 => {}
            Err(error) => return Err(error),
        }
        Ok(directory_buffer.read(marker, buffer))
    }

    fn rename(
        &self,
        context: &Self::FileContext,
        file_name: &U16CStr,
        new_file_name: &U16CStr,
        replace_if_exists: bool,
    ) -> winfsp::Result<()> {
        let source = vfs_path(file_name)?;
        let target = vfs_path(new_file_name)?;
        self.filesystem
            .rename_with_options(&source, &target, replace_if_exists)
            .map_err(map_vfs_error)?;
        self.move_paths(&source, &target)?;
        *context.path.write() = target;
        Ok(())
    }

    fn set_basic_info(
        &self,
        context: &Self::FileContext,
        file_attributes: u32,
        _creation_time: u64,
        _last_access_time: u64,
        _last_write_time: u64,
        _last_change_time: u64,
        file_info: &mut FileInfo,
    ) -> winfsp::Result<()> {
        if file_attributes != INVALID_FILE_ATTRIBUTES {
            self.set_readonly(context, file_attributes & FILE_ATTRIBUTE_READONLY.0 != 0)?;
        }
        *file_info = self.context_file_info(context)?;
        Ok(())
    }

    fn set_delete(
        &self,
        context: &Self::FileContext,
        _file_name: &U16CStr,
        delete_file: bool,
    ) -> winfsp::Result<()> {
        if delete_file {
            let path = context.path.read();
            let kind = match context.kind {
                FileKind::File => RemoveKind::File,
                FileKind::Directory => RemoveKind::Directory,
            };
            self.filesystem
                .validate_remove(&path, kind)
                .map_err(map_vfs_error)?;
        }
        Ok(())
    }

    fn set_file_size(
        &self,
        context: &Self::FileContext,
        new_size: u64,
        set_allocation_size: bool,
        file_info: &mut FileInfo,
    ) -> winfsp::Result<()> {
        if !context.can_write {
            return Err(STATUS_ACCESS_DENIED.into());
        }
        let current = self.context_metadata(context)?;
        if !set_allocation_size || new_size < current.len {
            self.with_file(context, |file| file.truncate(new_size))?;
        }
        *file_info = self.context_file_info(context)?;
        Ok(())
    }

    fn read(
        &self,
        context: &Self::FileContext,
        buffer: &mut [u8],
        offset: u64,
    ) -> winfsp::Result<u32> {
        // Windows has already checked the user handle's granted access. Cached
        // write-only handles can issue paging reads here, so rechecking the
        // original user access would incorrectly fail Cache Manager I/O.
        let read = self.with_file(context, |file| file.read(offset, buffer))?;
        if read == 0 && !buffer.is_empty() {
            return Err(STATUS_END_OF_FILE.into());
        }
        u32::try_from(read).map_err(|_| STATUS_INVALID_DEVICE_REQUEST.into())
    }

    fn write(
        &self,
        context: &Self::FileContext,
        buffer: &[u8],
        offset: u64,
        write_to_eof: bool,
        constrained_io: bool,
        file_info: &mut FileInfo,
    ) -> winfsp::Result<u32> {
        if !context.can_write {
            return Err(STATUS_ACCESS_DENIED.into());
        }
        let metadata = self.context_metadata(context)?;
        let offset = if write_to_eof { metadata.len } else { offset };
        let buffer = if constrained_io {
            if offset >= metadata.len {
                &[]
            } else {
                &buffer[..buffer.len().min((metadata.len - offset) as usize)]
            }
        } else {
            buffer
        };
        let written = self.with_file(context, |file| file.write(offset, buffer))?;
        *file_info = self.context_file_info(context)?;
        u32::try_from(written).map_err(|_| STATUS_INVALID_DEVICE_REQUEST.into())
    }

    fn get_volume_info(&self, volume_info: &mut VolumeInfo) -> winfsp::Result<()> {
        volume_info.total_size = VOLUME_SIZE;
        volume_info.free_size = VOLUME_SIZE;
        volume_info.set_volume_label("Polymer");
        Ok(())
    }
}
