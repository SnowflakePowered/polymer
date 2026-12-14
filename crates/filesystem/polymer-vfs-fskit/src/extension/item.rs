use crate::wire::{Attributes, Entry, ItemKind, WireTime};
use objc2::{AnyThread, DefinedClass, Encode, Encoding, define_class, msg_send, rc::Retained};
use objc2_foundation::NSObjectProtocol;
use objc2_fs_kit::{FSItem, FSItemAttributes, FSItemID, FSItemType};
use parking_lot::{Mutex, RwLock};
use std::{
    collections::HashSet,
    fs::File,
    io,
    os::unix::fs::FileExt,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

#[repr(C)]
#[derive(Clone, Copy)]
struct Timespec {
    tv_sec: libc::time_t,
    tv_nsec: libc::c_long,
}

unsafe impl Encode for Timespec {
    const ENCODING: Encoding = Encoding::Struct(
        "timespec",
        &[libc::time_t::ENCODING, libc::c_long::ENCODING],
    );
}

impl From<WireTime> for Timespec {
    fn from(value: WireTime) -> Self {
        Self {
            tv_sec: value.secs as libc::time_t,
            tv_nsec: value.nanos as libc::c_long,
        }
    }
}

pub(super) struct DirectFile {
    file: File,
    counter: Arc<AtomicUsize>,
}

impl DirectFile {
    pub fn new(file: File, counter: Arc<AtomicUsize>) -> Self {
        counter.fetch_add(1, Ordering::Relaxed);
        Self { file, counter }
    }

    pub fn read_at(&self, offset: u64, mut dst: &mut [u8]) -> io::Result<usize> {
        let mut total = 0;
        while !dst.is_empty() {
            match self.file.read_at(dst, offset + total as u64) {
                Ok(0) => break,
                Ok(count) => {
                    total += count;
                    dst = &mut dst[count..];
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
        Ok(total)
    }
}

impl Drop for DirectFile {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::Relaxed);
    }
}

#[derive(Clone)]
pub(super) enum ItemHandle {
    Direct(Arc<DirectFile>),
    Rpc { id: u64, read: bool, write: bool },
}

impl ItemHandle {
    pub fn satisfies(&self, read: bool, write: bool) -> bool {
        match self {
            Self::Direct(_) => !write,
            Self::Rpc {
                read: r, write: w, ..
            } => (!read || *r) && (!write || *w),
        }
    }

    pub fn modes(&self) -> (bool, bool) {
        match self {
            Self::Direct(_) => (true, false),
            Self::Rpc { read, write, .. } => (*read, *write),
        }
    }
}

pub(super) struct ItemState {
    pub id: u64,
    pub kind: ItemKind,
    pub path: RwLock<Vec<u8>>,
    pub immutable: Option<Attributes>,
    pub link_target: OnceLock<Vec<u8>>,
    pub immutable_children: OnceLock<HashSet<Vec<u8>>>,
    pub handle: Mutex<Option<ItemHandle>>,
    pub entries: Mutex<DirectorySnapshot>,
}

#[derive(Default)]
pub(super) struct DirectorySnapshot {
    pub verifier: u64,
    pub attributes: bool,
    pub entries: Vec<Entry>,
}

define_class!(
    #[unsafe(super(FSItem))]
    #[ivars = ItemState]
    pub(super) struct Item;
    unsafe impl NSObjectProtocol for Item {}
);
impl Item {
    pub fn new(id: u64, path: Vec<u8>, attributes: &Attributes) -> Retained<Self> {
        let item = Self::alloc().set_ivars(ItemState {
            id,
            kind: attributes.kind,
            path: RwLock::new(path),
            immutable: attributes.immutable.then(|| attributes.clone()),
            link_target: OnceLock::new(),
            immutable_children: OnceLock::new(),
            handle: Mutex::new(None),
            entries: Mutex::new(DirectorySnapshot::default()),
        });
        unsafe { msg_send![super(item), init] }
    }
    pub fn path(&self) -> Vec<u8> {
        self.ivars().path.read().clone()
    }
    pub fn item_type(kind: ItemKind) -> FSItemType {
        match kind {
            ItemKind::Directory => FSItemType::Directory,
            ItemKind::File => FSItemType::File,
            ItemKind::Symlink => FSItemType::Symlink,
        }
    }
    pub fn attributes(&self, value: &Attributes, parent_id: u64) -> Retained<FSItemAttributes> {
        unsafe {
            let result = FSItemAttributes::new();
            result.setType(Self::item_type(value.kind));
            result.setMode(value.mode);
            result.setSize(value.size);
            result.setAllocSize(value.size.div_ceil(4096) * 4096);
            result.setFileID(FSItemID(self.ivars().id));
            result.setParentID(FSItemID(parent_id));
            result.setLinkCount(1);
            result.setUid(libc::getuid());
            result.setGid(libc::getgid());
            result.setInhibitKernelOffloadedIO(true);
            let modified = Timespec::from(value.modified);
            let changed = Timespec::from(value.changed);
            let created = Timespec::from(value.created);
            let _: () = msg_send![&result, setModifyTime: modified];
            let _: () = msg_send![&result, setChangeTime: changed];
            let _: () = msg_send![&result, setBirthTime: created];
            let _: () = msg_send![&result, setAccessTime: modified];
            result
        }
    }
}
