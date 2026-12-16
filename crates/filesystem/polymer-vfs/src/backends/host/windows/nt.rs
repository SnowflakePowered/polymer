use super::super::HostOpen;
use crate::{
    DirectoryEntry, FileKind, Metadata, MetadataChanges, OpenFile, OpenOptions, Timestamps,
    VfsComponent, VfsError, VfsPathBuf, VfsResult,
};
use std::{
    fs::File,
    mem::{offset_of, size_of, size_of_val},
    os::windows::{fs::MetadataExt, io::AsRawHandle, io::FromRawHandle},
    path::Path,
    ptr,
};
use windows::{
    Wdk::{
        Foundation::OBJECT_ATTRIBUTES,
        Storage::FileSystem::{
            FILE_OPEN, FILE_OPEN_FOR_BACKUP_INTENT, FILE_OPEN_REPARSE_POINT,
            FILE_RENAME_INFORMATION, FILE_RENAME_POSIX_SEMANTICS, FILE_RENAME_REPLACE_IF_EXISTS,
            FILE_SYNCHRONOUS_IO_NONALERT, FileRenameInformation, FileRenameInformationEx,
            NTCREATEFILE_CREATE_DISPOSITION, NTCREATEFILE_CREATE_OPTIONS, NtCreateFile,
            NtSetInformationFile, RtlNtStatusToDosErrorNoTeb,
        },
    },
    Win32::{
        Foundation::{
            ERROR_NO_MORE_FILES, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, NTSTATUS,
            OBJ_CASE_INSENSITIVE, STATUS_OBJECT_NAME_COLLISION, STATUS_OBJECT_NAME_NOT_FOUND,
            STATUS_OBJECT_PATH_NOT_FOUND, UNICODE_STRING,
        },
        Storage::FileSystem::{
            CreateFileW, DELETE, FILE_ACCESS_RIGHTS, FILE_ATTRIBUTE_DIRECTORY,
            FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_ATTRIBUTE_SPARSE_FILE, FILE_BASIC_INFO, FILE_DISPOSITION_FLAG_DELETE,
            FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
            FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX, FILE_DISPOSITION_INFO_EX_FLAGS,
            FILE_END_OF_FILE_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_FLAGS_AND_ATTRIBUTES, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
            FILE_ID_BOTH_DIR_INFO, FILE_INFO_BY_HANDLE_CLASS, FILE_SHARE_DELETE, FILE_SHARE_MODE,
            FILE_SHARE_READ, FILE_SHARE_WRITE, FileBasicInfo, FileDispositionInfo,
            FileDispositionInfoEx, FileEndOfFileInfo, FileIdBothDirectoryInfo,
            FileIdBothDirectoryRestartInfo, GetFileInformationByHandleEx, OPEN_EXISTING,
            ReOpenFile, SetFileInformationByHandle,
        },
        System::IO::IO_STATUS_BLOCK,
    },
    core::{HSTRING, PWSTR},
};

const SHARE_ALL: FILE_SHARE_MODE =
    FILE_SHARE_MODE(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0);

/// NT and Win32 operations on a borrowed host handle.
#[derive(Clone, Copy)]
pub(super) struct WinHandle<'a>(pub(super) &'a File);

impl WinHandle<'_> {
    pub(super) fn open_root(path: &Path, writable: bool, directory: bool) -> VfsResult<File> {
        let path = HSTRING::from(path.as_os_str());
        let access = GENERIC_READ.0 | if writable { GENERIC_WRITE.0 } else { 0 };
        let flags = FILE_FLAG_OPEN_REPARSE_POINT
            | if directory {
                FILE_FLAG_BACKUP_SEMANTICS
            } else {
                FILE_FLAGS_AND_ATTRIBUTES(0)
            };
        let handle =
            unsafe { CreateFileW(&path, access, SHARE_ALL, None, OPEN_EXISTING, flags, None) }
                .map_err(|_| std::io::Error::last_os_error())?;
        let file = unsafe { File::from_raw_handle(handle.0) };
        WinHandle(&file).reject_reparse_point()?;
        Ok(file)
    }

    pub(super) fn desired_access(writable: bool) -> FILE_ACCESS_RIGHTS {
        FILE_ACCESS_RIGHTS(
            FILE_GENERIC_READ.0
                | if writable {
                    FILE_GENERIC_WRITE.0 | DELETE.0
                } else {
                    0
                },
        )
    }

    pub(super) fn nt_error(status: NTSTATUS) -> VfsError {
        let error = unsafe { RtlNtStatusToDosErrorNoTeb(status) };
        std::io::Error::from_raw_os_error(error as i32).into()
    }

    const BASE_OPTIONS: NTCREATEFILE_CREATE_OPTIONS = NTCREATEFILE_CREATE_OPTIONS(
        FILE_OPEN_FOR_BACKUP_INTENT.0
            | FILE_OPEN_REPARSE_POINT.0
            | FILE_SYNCHRONOUS_IO_NONALERT.0,
    );

    pub(super) fn open_existing(self, name: &[u16], writable: bool) -> VfsResult<Option<File>> {
        match self.open_relative(
            name,
            Self::desired_access(writable),
            FILE_OPEN,
            Self::BASE_OPTIONS,
        ) {
            Ok(handle) => {
                WinHandle(&handle).reject_reparse_point()?;
                Ok(Some(handle))
            }
            Err(status)
                if status == STATUS_OBJECT_NAME_NOT_FOUND
                    || status == STATUS_OBJECT_PATH_NOT_FOUND =>
            {
                Ok(None)
            }
            Err(status) => Err(Self::nt_error(status)),
        }
    }

    pub(super) fn create_child(
        self,
        name: &[u16],
        disposition: NTCREATEFILE_CREATE_DISPOSITION,
        extra_options: NTCREATEFILE_CREATE_OPTIONS,
    ) -> VfsResult<File> {
        let handle = match self.open_relative(
            name,
            Self::desired_access(true),
            disposition,
            NTCREATEFILE_CREATE_OPTIONS(Self::BASE_OPTIONS.0 | extra_options.0),
        ) {
            Ok(handle) => handle,
            Err(status) if status == STATUS_OBJECT_NAME_COLLISION => {
                return Err(VfsError::AlreadyExists(VfsPathBuf::root()));
            }
            Err(status) => return Err(Self::nt_error(status)),
        };
        WinHandle(&handle).reject_reparse_point()?;
        Ok(handle)
    }

    pub(super) fn open_relative(
        self,
        name: &[u16],
        desired_access: FILE_ACCESS_RIGHTS,
        disposition: NTCREATEFILE_CREATE_DISPOSITION,
        options: NTCREATEFILE_CREATE_OPTIONS,
    ) -> Result<File, NTSTATUS> {
        let byte_len = u16::try_from(name.len().saturating_mul(size_of::<u16>()))
            .map_err(|_| windows::Win32::Foundation::STATUS_NAME_TOO_LONG)?;
        let unicode = UNICODE_STRING {
            Length: byte_len,
            MaximumLength: byte_len,
            Buffer: PWSTR(name.as_ptr().cast_mut()),
        };
        let attributes = OBJECT_ATTRIBUTES {
            Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
            RootDirectory: self.raw(),
            ObjectName: &unicode,
            Attributes: OBJ_CASE_INSENSITIVE,
            SecurityDescriptor: ptr::null(),
            SecurityQualityOfService: ptr::null(),
        };
        let mut handle = HANDLE::default();
        let mut io_status = IO_STATUS_BLOCK::default();
        let status = unsafe {
            NtCreateFile(
                &mut handle,
                desired_access,
                &attributes,
                &mut io_status,
                None,
                FILE_ATTRIBUTE_NORMAL,
                SHARE_ALL,
                disposition,
                options,
                None,
                0,
            )
        };
        if status.is_err() {
            return Err(status);
        }
        Ok(unsafe { File::from_raw_handle(handle.0) })
    }

    pub(super) fn reopen(
        self,
        writable: bool,
        options: OpenOptions,
    ) -> VfsResult<Box<dyn OpenFile>> {
        if options.write || options.truncate {
            VfsError::require_writable(writable)?;
        }
        // Cached write-only Windows handles may generate paging reads. Keep the
        // captured backend handle readable; WinFSP still enforces the user-visible
        // granted access before dispatching ordinary reads.
        let access = GENERIC_READ.0 | if options.write { GENERIC_WRITE.0 } else { 0 };
        let handle =
            unsafe { ReOpenFile(self.raw(), access, SHARE_ALL, FILE_FLAGS_AND_ATTRIBUTES(0)) }
                .map_err(|_| std::io::Error::last_os_error())?;
        let file = unsafe { File::from_raw_handle(handle.0) };
        if options.truncate {
            file.set_len(0)?;
        }
        Ok(Box::new(HostOpen { file, writable }))
    }

    pub(super) fn set_metadata(
        self,
        writable: bool,
        changes: MetadataChanges,
        directory: bool,
    ) -> VfsResult<()> {
        VfsError::require_writable(writable)?;
        if let Some(len) = changes.len {
            if directory {
                return Err(VfsError::IsDirectory(VfsPathBuf::root()));
            }
            let info = FILE_END_OF_FILE_INFO {
                EndOfFile: i64::try_from(len)
                    .map_err(|_| VfsError::Unsupported("file length exceeds i64".into()))?,
            };
            self.set_information(FileEndOfFileInfo, &info)?;
        }
        if let Some(readonly) = changes.readonly {
            let mut info = FILE_BASIC_INFO::default();
            self.get_information(FileBasicInfo, &mut info)?;
            if readonly {
                info.FileAttributes |= FILE_ATTRIBUTE_READONLY.0;
            } else {
                info.FileAttributes &= !FILE_ATTRIBUTE_READONLY.0;
                if info.FileAttributes == 0 {
                    info.FileAttributes = FILE_ATTRIBUTE_NORMAL.0;
                }
            }
            self.set_information(FileBasicInfo, &info)?;
        }
        Ok(())
    }

    pub(super) fn require_regular_file(self) -> VfsResult<()> {
        self.reject_reparse_point()?;
        if !self.0.metadata()?.is_file() {
            return Err(VfsError::IsDirectory(VfsPathBuf::root()));
        }
        Ok(())
    }

    pub(super) fn require_directory(self) -> VfsResult<()> {
        self.reject_reparse_point()?;
        if !self.0.metadata()?.is_dir() {
            return Err(VfsError::NotDirectory(VfsPathBuf::root()));
        }
        Ok(())
    }

    pub(super) fn reject_reparse_point(self) -> VfsResult<()> {
        if self.0.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(VfsError::Unsupported(
                "links are not exposed by confined host volumes".into(),
            ));
        }
        Ok(())
    }

    pub(super) fn directory_entries(self, writable: bool) -> VfsResult<Vec<DirectoryEntry>> {
        const BUFFER_SIZE: usize = 64 * 1024;
        let mut storage = vec![0_u64; BUFFER_SIZE / size_of::<u64>()];
        let mut restart = true;
        let mut entries = Vec::new();
        loop {
            storage.fill(0);
            let class = if restart {
                FileIdBothDirectoryRestartInfo
            } else {
                FileIdBothDirectoryInfo
            };
            let result = unsafe {
                GetFileInformationByHandleEx(
                    self.raw(),
                    class,
                    storage.as_mut_ptr().cast(),
                    BUFFER_SIZE as u32,
                )
            };
            if result.is_err() {
                let error = unsafe { GetLastError() };
                if error == ERROR_NO_MORE_FILES {
                    break;
                }
                return Err(std::io::Error::from_raw_os_error(error.0 as i32).into());
            }
            restart = false;
            let bytes = storage.as_ptr().cast::<u8>();
            let mut offset = 0_usize;
            loop {
                if offset + offset_of!(FILE_ID_BOTH_DIR_INFO, FileName) > BUFFER_SIZE {
                    return Err(VfsError::Unsupported(
                        "invalid directory information returned by Windows".into(),
                    ));
                }
                let entry = unsafe { &*bytes.add(offset).cast::<FILE_ID_BOTH_DIR_INFO>() };
                let name_len = entry.FileNameLength as usize / size_of::<u16>();
                let name_end = offset
                    + offset_of!(FILE_ID_BOTH_DIR_INFO, FileName)
                    + name_len * size_of::<u16>();
                if name_end > BUFFER_SIZE {
                    return Err(VfsError::Unsupported(
                        "invalid directory name returned by Windows".into(),
                    ));
                }
                if entry.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                    return Err(VfsError::Unsupported(
                        "links are not exposed by confined host volumes".into(),
                    ));
                }
                let name = unsafe {
                    std::slice::from_raw_parts(
                        ptr::addr_of!(entry.FileName).cast::<u16>(),
                        name_len,
                    )
                };
                if name != [b'.' as u16] && name != [b'.' as u16, b'.' as u16] {
                    let kind = if entry.FileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0 {
                        FileKind::Directory
                    } else {
                        FileKind::File
                    };
                    entries.push(DirectoryEntry {
                        name: VfsComponent::from_units(name.to_vec())?,
                        metadata: Metadata {
                            kind,
                            len: if kind == FileKind::File {
                                entry.EndOfFile as u64
                            } else {
                                0
                            },
                            readonly: !writable
                                || entry.FileAttributes & FILE_ATTRIBUTE_READONLY.0 != 0,
                            sparse: entry.FileAttributes & FILE_ATTRIBUTE_SPARSE_FILE.0 != 0,
                            timestamps: Timestamps::default(),
                        },
                    });
                }
                if entry.NextEntryOffset == 0 {
                    break;
                }
                offset = offset
                    .checked_add(entry.NextEntryOffset as usize)
                    .ok_or_else(|| {
                        VfsError::Unsupported("directory information offset overflowed".into())
                    })?;
            }
        }
        Ok(entries)
    }

    pub(super) fn rename(
        self,
        target_parent: &File,
        name: &VfsComponent,
        replace_if_exists: bool,
    ) -> VfsResult<()> {
        let name_bytes = size_of_val(name.as_slice());
        let total = size_of::<FILE_RENAME_INFORMATION>() + name_bytes;
        let mut storage = vec![0_u64; total.div_ceil(size_of::<u64>())];
        let info = storage.as_mut_ptr().cast::<FILE_RENAME_INFORMATION>();
        let mut io_status = IO_STATUS_BLOCK::default();
        unsafe {
            let information_class = if replace_if_exists {
                (*info).Anonymous.Flags =
                    FILE_RENAME_REPLACE_IF_EXISTS | FILE_RENAME_POSIX_SEMANTICS;
                FileRenameInformationEx
            } else {
                (*info).Anonymous.ReplaceIfExists = false;
                FileRenameInformation
            };
            (*info).RootDirectory = WinHandle(target_parent).raw();
            (*info).FileNameLength = name_bytes as u32;
            ptr::addr_of_mut!((*info).FileName)
                .cast::<u16>()
                .copy_from_nonoverlapping(name.as_slice().as_ptr(), name.as_slice().len());
            let status = NtSetInformationFile(
                self.raw(),
                &mut io_status,
                info.cast(),
                total as u32,
                information_class,
            );
            if status.is_err() {
                return Err(Self::nt_error(status));
            }
        }
        Ok(())
    }

    pub(super) fn delete(self) -> VfsResult<()> {
        let posix = FILE_DISPOSITION_INFO_EX {
            Flags: FILE_DISPOSITION_INFO_EX_FLAGS(
                FILE_DISPOSITION_FLAG_DELETE.0 | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS.0,
            ),
        };
        self.set_information(FileDispositionInfoEx, &posix)
            .or_else(|_| {
                let info = FILE_DISPOSITION_INFO { DeleteFile: true };
                self.set_information(FileDispositionInfo, &info)
            })
    }

    pub(super) fn detach(self) -> VfsResult<()> {
        let info = FILE_DISPOSITION_INFO_EX {
            Flags: FILE_DISPOSITION_INFO_EX_FLAGS(
                FILE_DISPOSITION_FLAG_DELETE.0
                    | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS.0
                    | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE.0,
            ),
        };
        self.set_information(FileDispositionInfoEx, &info)
    }

    fn get_information<T>(self, class: FILE_INFO_BY_HANDLE_CLASS, output: &mut T) -> VfsResult<()> {
        unsafe {
            GetFileInformationByHandleEx(
                self.raw(),
                class,
                ptr::from_mut(output).cast(),
                size_of::<T>() as u32,
            )
        }
        .map_err(|_| std::io::Error::last_os_error())?;
        Ok(())
    }

    fn set_information<T>(self, class: FILE_INFO_BY_HANDLE_CLASS, input: &T) -> VfsResult<()> {
        unsafe {
            SetFileInformationByHandle(
                self.raw(),
                class,
                ptr::from_ref(input).cast(),
                size_of::<T>() as u32,
            )
        }
        .map_err(|_| std::io::Error::last_os_error())?;
        Ok(())
    }

    fn raw(self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }
}

pub(in super::super) fn metadata_for(file: &File, writable: bool) -> VfsResult<Metadata> {
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(VfsError::Unsupported(
            "host volume exposes only files and directories".into(),
        ));
    }
    Ok(Metadata {
        kind: FileKind::File,
        len: metadata.len(),
        readonly: !writable || metadata.file_attributes() & FILE_ATTRIBUTE_READONLY.0 != 0,
        sparse: metadata.file_attributes() & FILE_ATTRIBUTE_SPARSE_FILE.0 != 0,
        timestamps: Timestamps::default(),
    })
}
