mod operations;
use super::{
    connection::{Connection, Error, Resource},
    handler::*,
    item::{DirectFile, Item, ItemHandle},
};
use crate::wire::{Attributes, Entry, ItemKind, MAX_IO, Request, Response, WireTime};
use dashmap::{DashMap, DashSet};
use objc2::{AnyThread, DefinedClass, define_class, msg_send, rc::Retained};
use objc2_foundation::{NSData, NSError, NSObjectProtocol};
use objc2_fs_kit::*;
use parking_lot::RwLock;
use std::{
    io, ptr,
    sync::{
        Arc,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};

pub(super) struct State {
    connection: Connection,
    items: DashMap<Vec<u8>, Retained<Item>>,
    ids: DashSet<u64>,
    next: AtomicU64,
    direct_fds: Arc<AtomicUsize>,
    direct_fd_limit: usize,
    namespace: RwLock<()>,
    readonly: bool,
}

type Reply<T> = block2::DynBlock<dyn Fn(*mut T, *mut NSError)>;
type Done = block2::DynBlock<dyn Fn(*mut NSError)>;

define_class!(
    #[unsafe(super(FSVolume))]
    #[ivars = State]
    pub(super) struct Volume;
    unsafe impl NSObjectProtocol for Volume {}
    impl Volume {
        #[unsafe(method(enableOpenUnlinkEmulation))]
        fn enable_open_unlink_emulation(&self) -> bool {
            true
        }
    }
    unsafe impl FSVolumePathConfOperations for Volume {
        #[unsafe(method(maximumLinkCount))]
        #[allow(unused_variables, unused_unsafe)]
        unsafe fn maximum_link_count(&self) -> isize {
            unsafe { 1 }
        }
        #[unsafe(method(maximumNameLength))]
        #[allow(unused_variables, unused_unsafe)]
        unsafe fn maximum_name_length(&self) -> isize {
            unsafe { 255 }
        }
        #[unsafe(method(restrictsOwnershipChanges))]
        #[allow(unused_variables, unused_unsafe)]
        unsafe fn restricts_ownership_changes(&self) -> bool {
            unsafe { true }
        }
        #[unsafe(method(truncatesLongNames))]
        #[allow(unused_variables, unused_unsafe)]
        unsafe fn truncates_long_names(&self) -> bool {
            unsafe { false }
        }
        #[unsafe(method(maximumXattrSize))]
        #[allow(unused_variables, unused_unsafe)]
        unsafe fn maximum_xattr_size(&self) -> isize {
            unsafe { 0 }
        }
        #[unsafe(method(maximumXattrSizeInBits))]
        #[allow(unused_variables, unused_unsafe)]
        unsafe fn maximum_xattr_size_in_bits(&self) -> isize {
            unsafe { 0 }
        }
        #[unsafe(method(maximumFileSize))]
        #[allow(unused_variables, unused_unsafe)]
        unsafe fn maximum_file_size(&self) -> u64 {
            unsafe { i64::MAX as u64 }
        }
        #[unsafe(method(maximumFileSizeInBits))]
        #[allow(unused_variables, unused_unsafe)]
        unsafe fn maximum_file_size_in_bits(&self) -> isize {
            unsafe { 63 }
        }
    }
    unsafe impl FSVolumeHandler for Volume {
        #[unsafe(method_id(supportedVolumeCapabilities))]
        #[allow(unused_variables, unused_unsafe)]
        unsafe fn supported_volume_capabilities(&self) -> Retained<FSVolumeSupportedCapabilities> {
            unsafe {
                let caps = FSVolumeSupportedCapabilities::new();
                caps.setSupports64BitObjectIDs(true);
                caps.setSupportsPersistentObjectIDs(true);
                caps.setSupportsSymbolicLinks(true);
                caps.setSupportsFastStatFS(true);
                caps.setDoesNotSupportVolumeSizes(true);
                caps.setDoesNotSupportSettingFilePermissions(true);
                caps.setCaseFormat(FSVolumeCaseFormat::Sensitive);
                caps
            }
        }
        #[unsafe(method_id(volumeStatistics))]
        #[allow(unused_variables, unused_unsafe)]
        unsafe fn volume_statistics(&self) -> Retained<FSStatFSResult> {
            unsafe {
                let stats = FSStatFSResult::initWithFileSystemTypeName(
                    FSStatFSResult::alloc(),
                    &objc2_foundation::NSString::from_str("Polymer"),
                );
                stats.setBlockSize(4096);
                stats.setIoSize(MAX_IO as isize);
                if let Some(host) = Self::host_statfs() {
                    let block = u64::from(host.f_bsize);
                    let total = host.f_blocks * block;
                    let available = host.f_bavail * block;
                    let free = host.f_bfree * block;
                    stats.setTotalBytes(total);
                    stats.setAvailableBytes(available);
                    stats.setFreeBytes(free);
                    stats.setUsedBytes(total - free);
                    stats.setTotalBlocks(total / 4096);
                    stats.setAvailableBlocks(available / 4096);
                    stats.setFreeBlocks(free / 4096);
                    stats.setUsedBlocks((total - free) / 4096);
                }
                stats
            }
        }
        #[unsafe(method(activateVolumeWithOptions:replyHandler:))]
        fn activate_volume(&self, _options: &FSTaskOptions, reply: &Reply<FSActivateResult>) {
            Self::respond(reply, self.with_read(|| self.activate()));
        }
        #[unsafe(method(deactivateVolumeWithOptions:replyHandler:))]
        fn deactivate_volume(&self, _options: FSDeactivateOptions, reply: &Done) {
            self.with_write(|| {
                self.ivars().items.clear();
                self.ivars().ids.clear();
            });
            Self::finish(reply, Ok(()));
        }
        #[unsafe(method(mountWithOptions:replyHandler:))]
        fn mount_volume(&self, _options: &FSTaskOptions, reply: &Done) {
            Self::finish(reply, self.with_read(|| self.call(Request::Sync).map(drop)));
        }
        #[unsafe(method(unmountWithReplyHandler:))]
        fn unmount_volume(&self, reply: &block2::DynBlock<dyn Fn()>) {
            let _ = self.with_write(|| self.synchronize());
            reply.call(());
        }
        #[unsafe(method(synchronizeWithFlags:replyHandler:))]
        fn synchronize_volume(&self, _flags: FSSyncFlags, reply: &Done) {
            Self::finish(reply, self.with_read(|| self.synchronize()));
        }
        #[unsafe(method(lookupItemNamed:inDirectory:context:replyHandler:))]
        fn lookup_item(
            &self,
            name: &FSFileName,
            directory: &FSItem,
            _context: &FSContext,
            reply: &Reply<FSLookupItemResult>,
        ) {
            Self::respond(reply, self.with_read(|| self.lookup(directory, name)));
        }
        #[unsafe(method(reclaimItem:replyHandler:))]
        fn reclaim_item(&self, item: &FSItem, reply: &Done) {
            Self::finish(reply, self.reclaim(item));
        }
        #[unsafe(method(createItemNamed:type:inDirectory:attributes:context:replyHandler:))]
        fn create_item(
            &self,
            name: &FSFileName,
            kind: FSItemType,
            directory: &FSItem,
            attributes: &FSItemSetAttributesRequest,
            _context: &FSContext,
            reply: &Reply<FSCreateItemResult>,
        ) {
            Self::respond(
                reply,
                self.with_read(|| self.create(directory, name, kind, attributes)),
            );
        }
        #[unsafe(method(createSymbolicLinkNamed:inDirectory:attributes:linkContents:context:replyHandler:))]
        fn create_symbolic_link(
            &self,
            _name: &FSFileName,
            _directory: &FSItem,
            _attributes: &FSItemSetAttributesRequest,
            _contents: &FSFileName,
            _context: &FSContext,
            reply: &Reply<FSCreateSymlinkResult>,
        ) {
            Self::respond(reply, Err(io::Error::from_raw_os_error(libc::ENOTSUP)));
        }
        #[unsafe(method(createLinkToItem:named:inDirectory:context:replyHandler:))]
        fn create_link(
            &self,
            _item: &FSItem,
            _name: &FSFileName,
            _directory: &FSItem,
            _context: &FSContext,
            reply: &Reply<FSCreateLinkResult>,
        ) {
            Self::respond(reply, Err(io::Error::from_raw_os_error(libc::ENOTSUP)));
        }
        #[unsafe(method(renameItem:inDirectory:named:toNewName:inDirectory:overItem:context:replyHandler:))]
        #[allow(clippy::too_many_arguments)]
        fn rename_item(
            &self,
            item: &FSItem,
            source_directory: &FSItem,
            _source_name: &FSFileName,
            destination_name: &FSFileName,
            destination_directory: &FSItem,
            over_item: Option<&FSItem>,
            _context: &FSContext,
            reply: &Reply<FSRenameItemResult>,
        ) {
            Self::respond(
                reply,
                self.with_write(|| {
                    self.rename(
                        item,
                        source_directory,
                        destination_directory,
                        destination_name,
                        over_item,
                    )
                }),
            );
        }
        #[unsafe(method(removeItem:named:fromDirectory:context:replyHandler:))]
        fn remove_item(
            &self,
            item: &FSItem,
            name: &FSFileName,
            directory: &FSItem,
            _context: &FSContext,
            reply: &Reply<FSRemoveItemResult>,
        ) {
            Self::respond(reply, self.with_write(|| self.remove(item, directory, name)));
        }
        #[unsafe(method(getAttributes:ofItem:context:replyHandler:))]
        fn get_attributes(
            &self,
            _desired: &FSItemGetAttributesRequest,
            item: Option<&FSItem>,
            _context: &FSContext,
            reply: &Reply<FSGetAttributesResult>,
        ) {
            Self::respond(reply, self.with_read(|| self.stat(item)));
        }
        #[unsafe(method(setAttributes:onItem:context:replyHandler:))]
        fn set_attributes_on_item(
            &self,
            attributes: &FSItemSetAttributesRequest,
            item: &FSItem,
            _context: &FSContext,
            reply: &Reply<FSSetAttributesResult>,
        ) {
            Self::respond(reply, self.with_read(|| self.set_attributes(item, attributes)));
        }
        #[unsafe(method(enumerateDirectory:startingAtCookie:verifier:providingAttributes:usingPacker:context:replyHandler:))]
        #[allow(clippy::too_many_arguments)]
        fn enumerate_directory(
            &self,
            directory: &FSItem,
            cookie: FSDirectoryCookie,
            verifier: FSDirectoryVerifier,
            attributes: Option<&FSItemGetAttributesRequest>,
            packer: &FSDirectoryEntryPacker,
            _context: &FSContext,
            reply: &Reply<FSEnumerateDirectoryResult>,
        ) {
            Self::respond(
                reply,
                self.with_read(|| {
                    self.enumerate(directory, cookie, verifier, attributes.is_some(), packer)
                }),
            );
        }
        #[unsafe(method(readSymbolicLink:context:replyHandler:))]
        fn read_symbolic_link(
            &self,
            item: &FSItem,
            _context: &FSContext,
            reply: &Reply<FSReadSymlinkResult>,
        ) {
            Self::respond(reply, self.with_read(|| self.read_link(item)));
        }
    }
    unsafe impl FSVolumeDataCacheHandler for Volume {
        #[unsafe(method(openItem:modes:cacheMode:context:replyHandler:))]
        fn open_item(
            &self,
            item: &FSItem,
            modes: FSVolumeOpenModes,
            cache_mode: FSDataCacheMode,
            _context: &FSContext,
            reply: &Reply<FSOpenItemResult>,
        ) {
            Self::respond(reply, self.with_read(|| self.open(item, modes, cache_mode)));
        }
        #[unsafe(method(closeItem:context:replyHandler:))]
        fn close_item(
            &self,
            item: &FSItem,
            _context: &FSContext,
            reply: &block2::DynBlock<dyn Fn()>,
        ) {
            let _ = self.with_read(|| self.close(item));
            reply.call(());
        }
        #[unsafe(method(upgradeItem:cacheMode:context:replyHandler:))]
        fn upgrade_item(
            &self,
            item: &FSItem,
            cache_mode: FSDataCacheMode,
            _context: &FSContext,
            reply: &Reply<FSUpgradeItemResult>,
        ) {
            Self::respond(reply, self.with_read(|| self.upgrade(item, cache_mode)));
        }
    }
    unsafe impl FSVolumeReadWriteHandler for Volume {
        #[unsafe(method(readFromFile:offset:length:intoBuffer:replyHandler:))]
        fn read_from_file(
            &self,
            item: &FSItem,
            offset: libc::off_t,
            length: usize,
            buffer: &FSMutableFileDataBuffer,
            reply: &Reply<FSReadFileResult>,
        ) {
            Self::respond(reply, self.with_read(|| self.read(item, offset, length, buffer)));
        }
        #[unsafe(method(writeContents:toFile:atOffset:replyHandler:))]
        fn write_to_file(
            &self,
            contents: &NSData,
            item: &FSItem,
            offset: libc::off_t,
            reply: &Reply<FSWriteFileResult>,
        ) {
            Self::respond(reply, self.with_read(|| self.write(item, offset, contents)));
        }
    }
);
