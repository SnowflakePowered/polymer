use super::*;
use objc2::Message;
use parking_lot::{RwLockReadGuard, RwLockUpgradableReadGuard, RwLockWriteGuard};
use std::time::{SystemTime, UNIX_EPOCH};

impl Volume {
    pub(super) fn with_read<T>(&self, operation: impl FnOnce() -> T) -> T {
        let _guard = self.ivars().namespace.read();
        operation()
    }

    pub(super) fn with_write<T>(&self, operation: impl FnOnce() -> T) -> T {
        let _guard = self.ivars().namespace.write();
        operation()
    }

    pub(super) fn respond<T: Message>(reply: &Reply<T>, result: io::Result<Retained<T>>) {
        match result {
            Ok(object) => reply.call((Retained::as_ptr(&object).cast_mut(), ptr::null_mut())),
            Err(error) => reply.call((
                ptr::null_mut(),
                Retained::as_ptr(&Error::native(error)).cast_mut(),
            )),
        }
    }

    pub(super) fn finish(reply: &Done, result: io::Result<()>) {
        match result {
            Ok(()) => reply.call((ptr::null_mut(),)),
            Err(error) => reply.call((Retained::as_ptr(&Error::native(error)).cast_mut(),)),
        }
    }

    fn raise_fd_limit() -> usize {
        let mut limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0 {
            return 128;
        }
        let target = limit.rlim_max.min(10240);
        if limit.rlim_cur < target {
            let updated = libc::rlimit {
                rlim_cur: target,
                rlim_max: limit.rlim_max,
            };
            if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &updated) } == 0 {
                limit.rlim_cur = target;
            }
        }
        (limit.rlim_cur as usize / 2).clamp(64, 4096)
    }

    pub(super) fn host_statfs() -> Option<libc::statfs> {
        let mut host: libc::statfs = unsafe { std::mem::zeroed() };
        (unsafe { libc::statfs(c"/System/Volumes/Data".as_ptr(), &mut host) } == 0).then_some(host)
    }

    fn free_space() -> Retained<FSFreeSpace> {
        FSFreeSpace::noUpdate()
    }

    pub fn new(resource: &Resource, readonly: bool) -> io::Result<Retained<Self>> {
        let connection = Connection::connect(resource)?;
        let direct_fd_limit = Self::raise_fd_limit();
        let this = Self::alloc().set_ivars(State {
            connection,
            items: DashMap::new(),
            ids: DashSet::new(),
            next: AtomicU64::new(3),
            direct_fds: Arc::new(AtomicUsize::new(0)),
            direct_fd_limit,
            namespace: RwLock::new(()),
            readonly,
        });
        let name =
            unsafe { FSFileName::nameWithData(&NSData::with_bytes(resource.name.as_bytes())) };
        Ok(unsafe {
            msg_send![super(this), initWithVolumeID: &*resource.identifier(), volumeName: &*name]
        })
    }
    pub(super) fn call(&self, request: Request) -> io::Result<Response> {
        self.ivars().connection.call(&request)
    }
    pub(super) fn checked(item: &FSItem) -> io::Result<&Item> {
        item.downcast_ref()
            .ok_or_else(|| io::Error::from_raw_os_error(libc::EINVAL))
    }
    pub(super) fn writable(&self) -> io::Result<()> {
        if self.ivars().readonly {
            Err(io::Error::from_raw_os_error(libc::EROFS))
        } else {
            Ok(())
        }
    }
    fn directory_id(path: &[u8]) -> u64 {
        u64::from_le_bytes(
            blake3::hash(path).as_bytes()[..8]
                .try_into()
                .expect("eight hash bytes"),
        ) | 1 << 63
    }
    pub(super) fn parent_id(&self, path: &[u8]) -> u64 {
        if path == b"/" {
            return 1;
        }
        let Some(slash) = path.iter().rposition(|byte| *byte == b'/') else {
            return 2;
        };
        if slash == 0 {
            return 2;
        }
        let parent = &path[..slash];
        self.ivars()
            .items
            .get(parent)
            .map_or_else(|| Self::directory_id(parent), |entry| entry.ivars().id)
    }
    fn describe(&self, item: &Item) -> Retained<FSItemAttributes> {
        item.describe(self.parent_id(&item.path()))
    }
    fn update_and_describe(
        &self,
        item: &Item,
        attributes: &Attributes,
        link_count: u32,
    ) -> Retained<FSItemAttributes> {
        item.update_and_describe(attributes, self.parent_id(&item.path()), link_count)
    }
    pub(super) fn activate(&self) -> io::Result<Retained<FSActivateResult>> {
        let root = self.item(b"/".to_vec())?;
        FSActivateResult::initWithRootItem(FSActivateResult::alloc(), &root)
            .ok_or_else(Error::protocol)
    }
    pub(super) fn stat(
        &self,
        item: Option<&FSItem>,
    ) -> io::Result<Retained<FSGetAttributesResult>> {
        let item = Self::checked(item.ok_or_else(|| io::Error::from_raw_os_error(libc::ENOENT))?)?;
        let attrs = if !item.ivars().immutable {
            let Response::Attributes(attributes) =
                self.call(Request::Stat { path: item.path() })?
            else {
                return Err(Error::protocol());
            };
            self.update_and_describe(item, &attributes, 1)
        } else {
            self.describe(item)
        };
        FSGetAttributesResult::initWithAttributes(FSGetAttributesResult::alloc(), &attrs)
            .ok_or_else(Error::protocol)
    }
    pub(super) fn read_link(&self, item: &FSItem) -> io::Result<Retained<FSReadSymlinkResult>> {
        let item = Self::checked(item)?;
        let target = match item.ivars().link_target.get() {
            Some(target) => target.clone(),
            None => {
                let Response::Link(target) = self.call(Request::ReadLink { path: item.path() })?
                else {
                    return Err(Error::protocol());
                };
                if item.ivars().immutable {
                    let _ = item.ivars().link_target.set(target.clone());
                }
                target
            }
        };
        let contents = unsafe { FSFileName::nameWithData(&NSData::with_bytes(&target)) };
        FSReadSymlinkResult::initWithContents(
            FSReadSymlinkResult::alloc(),
            &contents,
            &self.describe(item),
        )
        .ok_or_else(Error::protocol)
    }
    pub(super) fn lookup(
        &self,
        directory: &FSItem,
        name: &FSFileName,
    ) -> io::Result<Retained<FSLookupItemResult>> {
        let path = Self::child_path(directory, name)?;
        let cached = self
            .ivars()
            .items
            .get(&path)
            .filter(|existing| existing.ivars().immutable)
            .map(|existing| existing.clone());
        let item = match cached {
            Some(item) => item,
            None => {
                if let Some(children) = Self::checked(directory)?.ivars().immutable_children.get() {
                    let raw = unsafe { name.data().to_vec() };
                    if !children.contains(&raw) {
                        return Err(io::Error::from_raw_os_error(libc::ENOENT));
                    }
                }
                self.item(path)?
            }
        };
        FSLookupItemResult::initWithFoundItem(
            FSLookupItemResult::alloc(),
            &item,
            name,
            &self.describe(&item),
        )
        .ok_or_else(Error::protocol)
    }
    pub(super) fn child_path(directory: &FSItem, name: &FSFileName) -> io::Result<Vec<u8>> {
        let name = unsafe { name.data().to_vec() };
        if name.is_empty()
            || name == b"."
            || name == b".."
            || name.contains(&b'/')
            || name.contains(&0)
        {
            return Err(io::Error::from_raw_os_error(libc::EINVAL));
        }
        let mut path = Self::checked(directory)?.path();
        if path != b"/" {
            path.push(b'/');
        }
        path.extend(name);
        Ok(path)
    }
    pub(super) fn item(&self, path: Vec<u8>) -> io::Result<Retained<Item>> {
        // Validate before publishing the item, even if its ID is already cached.
        let Response::Attributes(attributes) = self.call(Request::Stat { path: path.clone() })?
        else {
            return Err(Error::protocol());
        };
        Ok(self.item_with_attributes(path, &attributes))
    }
    pub(super) fn item_with_attributes(
        &self,
        path: Vec<u8>,
        attributes: &Attributes,
    ) -> Retained<Item> {
        let item = self
            .ivars()
            .items
            .entry(path.clone())
            .or_insert_with(|| {
                let hashed = if attributes.kind == ItemKind::Directory {
                    Self::directory_id(&path)
                } else {
                    let mut hasher = blake3::Hasher::new();
                    hasher
                        .update(&path)
                        .update(&attributes.size.to_le_bytes())
                        .update(&attributes.modified.secs.to_le_bytes())
                        .update(&attributes.modified.nanos.to_le_bytes());
                    u64::from_le_bytes(
                        hasher.finalize().as_bytes()[..8]
                            .try_into()
                            .expect("eight hash bytes"),
                    ) | 1 << 63
                };
                let id = if path == b"/" {
                    2
                } else if self.ivars().ids.insert(hashed) {
                    hashed
                } else {
                    self.ivars().next.fetch_add(1, Ordering::Relaxed)
                };
                Item::new(id, path, attributes)
            })
            .clone();
        item.update(attributes);
        item
    }
    fn requested(
        attrs: &FSItemSetAttributesRequest,
        directory: bool,
    ) -> (Option<u64>, Option<bool>) {
        let mut consumed = FSItemAttribute::empty();
        let size = unsafe {
            (attrs.isValid(FSItemAttribute::Size) && !directory).then(|| {
                consumed |= FSItemAttribute::Size;
                attrs.size()
            })
        };
        let readonly = unsafe {
            attrs.isValid(FSItemAttribute::Mode).then(|| {
                consumed |= FSItemAttribute::Mode;
                attrs.mode() & 0o222 == 0
            })
        };
        unsafe { attrs.setConsumedAttributes(consumed) };
        (size, readonly)
    }
    pub(super) fn create(
        &self,
        directory: &FSItem,
        name: &FSFileName,
        kind: FSItemType,
        attrs: &FSItemSetAttributesRequest,
    ) -> io::Result<Retained<FSCreateItemResult>> {
        self.writable()?;
        if kind != FSItemType::File && kind != FSItemType::Directory {
            return Err(io::Error::from_raw_os_error(libc::ENOTSUP));
        }
        let path = Self::child_path(directory, name)?;
        let (size, readonly) = Self::requested(attrs, kind == FSItemType::Directory);
        let Response::Changed(change) = self.call(Request::Create {
            path: path.clone(),
            directory: kind == FSItemType::Directory,
            size,
            readonly,
        })?
        else {
            return Err(Error::protocol());
        };
        let item = self.item_with_attributes(path, &change.item);
        let parent = Self::checked(directory)?;
        let parent_attrs = self.update_and_describe(parent, &change.directory, 1);
        FSCreateItemResult::initWithNewItem(
            FSCreateItemResult::alloc(),
            &item,
            name,
            &self.describe(&item),
            &parent_attrs,
            Some(&Self::free_space()),
        )
        .ok_or_else(Error::protocol)
    }
    pub(super) fn set_attributes(
        &self,
        item: &FSItem,
        attrs: &FSItemSetAttributesRequest,
    ) -> io::Result<Retained<FSSetAttributesResult>> {
        self.writable()?;
        let item = Self::checked(item)?;
        let (size, readonly) = Self::requested(attrs, item.ivars().kind == ItemKind::Directory);
        let _io_guard = size.map(|_| item.ivars().handle.write());
        let Response::Attributes(attributes) = self.call(Request::SetAttributes {
            path: item.path(),
            size,
            readonly,
        })?
        else {
            return Err(Error::protocol());
        };
        let updated = self.update_and_describe(item, &attributes, 1);
        FSSetAttributesResult::initWithAttributes(
            FSSetAttributesResult::alloc(),
            &updated,
            Some(&Self::free_space()),
        )
        .ok_or_else(Error::protocol)
    }
    fn coherency(&self, item: &Item, mode: FSDataCacheMode) -> FSKernelCacheCoherencyType {
        let attrs = item.ivars().attributes.lock();
        if mode == FSDataCacheMode::NONE || attrs.volatile {
            FSKernelCacheCoherencyType::NO_CACHE
        } else if mode == FSDataCacheMode::READ_WRITE_WITH_CACHE
            && !item.ivars().immutable
            && !self.ivars().readonly
            && (attrs.mode & 0o222) != 0
        {
            FSKernelCacheCoherencyType::WRITE_THROUGH
        } else {
            FSKernelCacheCoherencyType::READ_CACHE
        }
    }
    fn handle<'a>(
        &self,
        item: &'a Item,
        read: bool,
        write: bool,
    ) -> io::Result<RwLockReadGuard<'a, Option<ItemHandle>>> {
        let current = item.ivars().handle.upgradable_read();
        if current
            .as_ref()
            .is_some_and(|handle| handle.satisfies(read, write))
        {
            return Ok(RwLockUpgradableReadGuard::downgrade(current));
        }
        let mut current = RwLockUpgradableReadGuard::upgrade(current);
        let (prev_read, prev_write) = current.as_ref().map_or((false, false), ItemHandle::modes);
        let read = read || prev_read;
        let write = write || prev_write;
        let direct = self.ivars().direct_fds.load(Ordering::Relaxed) < self.ivars().direct_fd_limit;
        let (response, file) = self.ivars().connection.call_with_file(&Request::Open {
            path: item.path(),
            read,
            write,
            direct,
        })?;
        let next = match (response, file) {
            (Response::Direct, Some(file)) => ItemHandle::Direct {
                file: DirectFile::new(file, self.ivars().direct_fds.clone()),
                writable: write,
            },
            (Response::Handle(id), None) => ItemHandle::Rpc { id, read, write },
            _ => return Err(Error::protocol()),
        };
        if let Some(ItemHandle::Rpc { id, .. }) = current.replace(next) {
            self.call(Request::Close { handle: id })?;
        }
        Ok(RwLockWriteGuard::downgrade(current))
    }
    pub(super) fn open(
        &self,
        item: &FSItem,
        modes: FSVolumeOpenModes,
        mode: FSDataCacheMode,
    ) -> io::Result<Retained<FSOpenItemResult>> {
        let item = Self::checked(item)?;
        if item.ivars().kind != ItemKind::Directory {
            let write = modes.contains(FSVolumeOpenModes::Write);
            if write {
                self.writable()?;
            }
            drop(self.handle(item, modes.contains(FSVolumeOpenModes::Read), write)?);
        }
        FSOpenItemResult::initWithGrantedCoherency(
            FSOpenItemResult::alloc(),
            self.coherency(item, mode),
        )
        .ok_or_else(Error::protocol)
    }
    pub(super) fn upgrade(
        &self,
        item: &FSItem,
        mode: FSDataCacheMode,
    ) -> io::Result<Retained<FSUpgradeItemResult>> {
        FSUpgradeItemResult::initWithGrantedCoherency(
            FSUpgradeItemResult::alloc(),
            self.coherency(Self::checked(item)?, mode),
        )
        .ok_or_else(Error::protocol)
    }
    pub(super) fn close(&self, item: &FSItem) -> io::Result<()> {
        if let Some(ItemHandle::Rpc { id, .. }) = Self::checked(item)?.ivars().handle.write().take()
        {
            self.call(Request::Close { handle: id })?;
        }
        Ok(())
    }
    pub(super) fn reclaim(&self, item: &FSItem) -> io::Result<()> {
        let item = Self::checked(item)?;
        let mut rpc_id = None;
        let reclaimed = self.with_write(|| {
            item.try_reclaim(|| {
                let path = item.path();
                if path != b"/" {
                    let removed = self
                        .ivars()
                        .items
                        .remove_if(&path, |_, existing| existing.ivars().id == item.ivars().id);
                    if removed.is_some() {
                        self.ivars().ids.remove(&item.ivars().id);
                    }
                }
                if let Some(ItemHandle::Rpc { id, .. }) = item.ivars().handle.write().take() {
                    rpc_id = Some(id);
                }
            })
        });
        if reclaimed && let Some(handle) = rpc_id {
            self.call(Request::Close { handle })?;
        }
        Ok(())
    }
    pub(super) fn synchronize(&self) -> io::Result<()> {
        let items: Vec<_> = self
            .ivars()
            .items
            .iter()
            .map(|entry| entry.value().clone())
            .collect();
        for item in items {
            if let Some(ItemHandle::Direct {
                file,
                writable: true,
            }) = item.ivars().handle.read().as_ref()
            {
                file.sync()?;
            }
        }
        self.call(Request::Sync).map(drop)
    }
    pub(super) fn read(
        &self,
        item: &FSItem,
        offset: i64,
        length: usize,
        buffer: &FSMutableFileDataBuffer,
    ) -> io::Result<Retained<FSReadFileResult>> {
        let offset =
            u64::try_from(offset).map_err(|_| io::Error::from_raw_os_error(libc::EINVAL))?;
        let item = Self::checked(item)?;
        let length = length.min(MAX_IO).min(unsafe { buffer.length() });
        let slice = unsafe {
            std::slice::from_raw_parts_mut(buffer.mutableBytes().as_ptr().cast::<u8>(), length)
        };
        let guard = self.handle(item, true, false)?;
        let count = match guard.as_ref() {
            Some(ItemHandle::Direct { file, .. }) => file.read_at(offset, slice)?,
            Some(ItemHandle::Rpc { id, .. }) => self.ivars().connection.call_read(
                &Request::Read {
                    handle: *id,
                    offset,
                    length,
                },
                slice,
            )?,
            None => return Err(io::Error::from_raw_os_error(libc::EBADF)),
        };
        let attrs = item.record_read(
            offset.saturating_add(count as u64),
            self.parent_id(&item.path()),
        );
        drop(guard);
        FSReadFileResult::initWithBytesRead(FSReadFileResult::alloc(), count, &attrs)
            .ok_or_else(Error::protocol)
    }
    pub(super) fn write(
        &self,
        item: &FSItem,
        offset: i64,
        data: &NSData,
    ) -> io::Result<Retained<FSWriteFileResult>> {
        self.writable()?;
        let offset =
            u64::try_from(offset).map_err(|_| io::Error::from_raw_os_error(libc::EINVAL))?;
        let item = Self::checked(item)?;
        let bytes = unsafe { data.as_bytes_unchecked() };
        let guard = self.handle(item, false, true)?;
        let count = match guard.as_ref() {
            Some(ItemHandle::Direct { file, .. }) => file.write_at(offset, bytes)?,
            Some(ItemHandle::Rpc { id, .. }) => {
                let Response::Count(count) = self.call(Request::Write {
                    handle: *id,
                    offset,
                    data: bytes[..bytes.len().min(MAX_IO)].to_vec(),
                })?
                else {
                    return Err(Error::protocol());
                };
                count
            }
            None => return Err(io::Error::from_raw_os_error(libc::EBADF)),
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let now = WireTime {
            secs: now.as_secs() as i64,
            nanos: now.subsec_nanos(),
        };
        let attrs = item.record_write(
            offset.saturating_add(count as u64),
            now,
            self.parent_id(&item.path()),
        );
        drop(guard);
        FSWriteFileResult::initWithBytesWritten(
            FSWriteFileResult::alloc(),
            count,
            &attrs,
            Some(&Self::free_space()),
        )
        .ok_or_else(Error::protocol)
    }
    pub(super) fn remove(
        &self,
        item: &FSItem,
        directory: &FSItem,
        name: &FSFileName,
    ) -> io::Result<Retained<FSRemoveItemResult>> {
        self.writable()?;
        let path = Self::child_path(directory, name)?;
        let removed = Self::checked(item)?;
        if path != removed.path() {
            return Err(io::Error::from_raw_os_error(libc::ESTALE));
        }
        let Response::Changed(change) = self.call(Request::Remove {
            path: path.clone(),
            directory: removed.ivars().kind == ItemKind::Directory,
        })?
        else {
            return Err(Error::protocol());
        };
        if let Some((_, item)) = self.ivars().items.remove(&path) {
            self.ivars().ids.remove(&item.ivars().id);
        }
        let removed_attrs = self.update_and_describe(removed, &change.item, 0);
        let parent = Self::checked(directory)?;
        let parent_attrs = self.update_and_describe(parent, &change.directory, 1);
        FSRemoveItemResult::initWithItemAttributes(
            FSRemoveItemResult::alloc(),
            &removed_attrs,
            &parent_attrs,
            Some(&Self::free_space()),
        )
        .ok_or_else(Error::protocol)
    }
    fn relocate(&self, source: &[u8], target: &[u8]) {
        if let Some((_, item)) = self.ivars().items.remove(target) {
            self.ivars().ids.remove(&item.ivars().id);
        }
        let changed: Vec<_> = self
            .ivars()
            .items
            .iter()
            .filter(|entry| {
                entry.key() == source
                    || (entry.key().starts_with(source)
                        && entry.key().get(source.len()) == Some(&b'/'))
            })
            .map(|entry| (entry.key().clone(), entry.value().clone()))
            .collect();
        for (old, item) in changed {
            let mut path = target.to_vec();
            path.extend_from_slice(&old[source.len()..]);
            self.ivars().items.remove(&old);
            *item.ivars().path.write() = path.clone();
            self.ivars().items.insert(path, item);
        }
    }
    pub(super) fn rename(
        &self,
        item: &FSItem,
        source_directory: &FSItem,
        destination_directory: &FSItem,
        name: &FSFileName,
        over: Option<&FSItem>,
    ) -> io::Result<Retained<FSRenameItemResult>> {
        self.writable()?;
        let moved = Self::checked(item)?;
        let source = moved.path();
        let target = Self::child_path(destination_directory, name)?;
        let Response::Changed(change) = self.call(Request::Rename {
            source: source.clone(),
            target: target.clone(),
            replace: over.is_some(),
        })?
        else {
            return Err(Error::protocol());
        };
        if source != target {
            self.relocate(&source, &target);
        }
        if over.is_some() {
            let mut handle = moved.ivars().handle.write();
            if matches!(*handle, Some(ItemHandle::Direct { .. })) {
                handle.take();
            }
        }
        let moved_attrs = self.update_and_describe(moved, &change.item, 1);
        let from = Self::checked(source_directory)?;
        let from_attrs = self.update_and_describe(from, &change.directory, 1);
        let to = Self::checked(destination_directory)?;
        let to_attrs = if ptr::eq(from, to) {
            from_attrs.clone()
        } else {
            self.update_and_describe(
                to,
                change.destination.as_ref().unwrap_or(&change.directory),
                1,
            )
        };
        let replaced = match (over, &change.replaced) {
            (Some(over), Some(attributes)) => {
                let over = Self::checked(over)?;
                Some(self.update_and_describe(over, attributes, 0))
            }
            _ => None,
        };
        FSRenameItemResult::initWithNewName(
            FSRenameItemResult::alloc(),
            name,
            &moved_attrs,
            &from_attrs,
            &to_attrs,
            replaced.as_deref(),
            Some(&Self::free_space()),
        )
        .ok_or_else(Error::protocol)
    }
    pub(super) fn enumerate(
        &self,
        directory: &FSItem,
        cookie: u64,
        verifier: u64,
        attributes: bool,
        packer: &FSDirectoryEntryPacker,
    ) -> io::Result<Retained<FSEnumerateDirectoryResult>> {
        let item = Self::checked(directory)?;
        let mut snapshot = item.ivars().entries.lock();
        if cookie == 0 {
            let reuse = item.ivars().immutable
                && snapshot.verifier != 0
                && snapshot.attributes == attributes;
            if !reuse {
                let Response::Entries(mut listed) =
                    self.call(Request::List { path: item.path() })?
                else {
                    return Err(Error::protocol());
                };
                if item.ivars().immutable {
                    let _ = item
                        .ivars()
                        .immutable_children
                        .set(listed.iter().map(|entry| entry.name.clone()).collect());
                }
                if !attributes {
                    let attrs = Attributes {
                        kind: ItemKind::Directory,
                        size: 0,
                        mode: 0o555,
                        immutable: item.ivars().immutable,
                        volatile: false,
                        modified: WireTime::default(),
                        changed: WireTime::default(),
                        created: WireTime::default(),
                    };
                    listed.insert(
                        0,
                        Entry {
                            name: b"..".to_vec(),
                            attributes: attrs.clone(),
                        },
                    );
                    listed.insert(
                        0,
                        Entry {
                            name: b".".to_vec(),
                            attributes: attrs,
                        },
                    );
                }
                snapshot.verifier = snapshot.verifier.wrapping_add(1).max(1);
                snapshot.attributes = attributes;
                snapshot.entries = listed;
            }
        } else if verifier != snapshot.verifier || attributes != snapshot.attributes {
            // A concurrent scan replaced this snapshot. Ask FSKit to restart
            // instead of using a cookie against another enumeration's entries.
            return Err(io::Error::from_raw_os_error(
                FSErrorCode::InvalidDirectoryCookie.0 as i32,
            ));
        }
        let entries = &snapshot.entries;
        if cookie as usize > entries.len() {
            return Err(io::Error::from_raw_os_error(
                FSErrorCode::InvalidDirectoryCookie.0 as i32,
            ));
        }
        for (index, entry) in entries.iter().enumerate().skip(cookie as usize) {
            let name = unsafe { FSFileName::nameWithData(&NSData::with_bytes(&entry.name)) };
            let (child, parent_id) = if entry.name == b"." {
                (item.retain(), self.parent_id(&item.path()))
            } else if entry.name == b".." {
                let path: polymer_vfs::VfsPathBuf =
                    polymer_vfs::VfsPathBuf::from_units(item.path()).map_err(io::Error::other)?;
                let parent_path = path
                    .parent()
                    .unwrap_or_else(polymer_vfs::VfsPathBuf::root)
                    .as_slice()
                    .to_vec();
                let parent_id = self.parent_id(&parent_path);
                (self.item(parent_path)?, parent_id)
            } else {
                (
                    self.item_with_attributes(
                        Self::child_path(directory, &name)?,
                        &entry.attributes,
                    ),
                    item.ivars().id,
                )
            };
            let attrs = child.attributes(&entry.attributes, parent_id, 1);
            let packed = unsafe {
                packer.packEntryWithName_itemType_itemID_nextCookie_attributes(
                    &name,
                    Item::item_type(entry.attributes.kind),
                    FSItemID(child.ivars().id),
                    (index + 1) as u64,
                    attributes.then_some(&*attrs),
                )
            };
            if !packed {
                break;
            }
        }
        FSEnumerateDirectoryResult::initWithVerifier(
            FSEnumerateDirectoryResult::alloc(),
            snapshot.verifier,
        )
        .ok_or_else(Error::protocol)
    }
}
