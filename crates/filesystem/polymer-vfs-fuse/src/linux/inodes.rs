use dashmap::DashMap;
use fuser::{Errno, INodeNo};
use polymer_vfs::{VfsPathBuf, VfsPathUnit};
use std::sync::atomic::{AtomicU64, Ordering};

type PathKey = Vec<Vec<VfsPathUnit>>;

struct Inode {
    path: VfsPathBuf,
    lookups: u64,
}

pub(super) struct InodeTable {
    inodes: DashMap<u64, Inode>,
    paths: DashMap<PathKey, u64>,
    next: AtomicU64,
}

impl InodeTable {
    pub(super) fn new() -> Self {
        let root = VfsPathBuf::root();
        let table = Self {
            inodes: DashMap::new(),
            paths: DashMap::new(),
            next: AtomicU64::new(INodeNo::ROOT.0 + 1),
        };
        table
            .paths
            .insert(root.normalized_components(), INodeNo::ROOT.0);
        table.inodes.insert(
            INodeNo::ROOT.0,
            Inode {
                path: root,
                lookups: 1,
            },
        );
        table
    }

    pub(super) fn path(&self, ino: INodeNo) -> Result<VfsPathBuf, Errno> {
        self.inodes
            .get(&ino.0)
            .map(|inode| inode.path.clone())
            .ok_or(Errno::from_i32(libc::ESTALE))
    }

    pub(super) fn known(&self, path: &VfsPathBuf) -> Option<INodeNo> {
        self.paths
            .get(&path.normalized_components())
            .map(|ino| INodeNo(*ino))
    }

    pub(super) fn remember(&self, path: &VfsPathBuf) -> INodeNo {
        let mut entry = self.paths.entry(path.normalized_components()).or_insert(0);
        if let Some(mut inode) = self.inodes.get_mut(&*entry) {
            inode.lookups += 1;
            return INodeNo(*entry);
        }
        let ino = self.next.fetch_add(1, Ordering::Relaxed);
        self.inodes.insert(
            ino,
            Inode {
                path: path.clone(),
                lookups: 1,
            },
        );
        *entry = ino;
        INodeNo(ino)
    }

    pub(super) fn forget(&self, ino: INodeNo, count: u64) {
        if ino == INodeNo::ROOT {
            return;
        }
        if let Some(mut inode) = self.inodes.get_mut(&ino.0) {
            inode.lookups = inode.lookups.saturating_sub(count);
        }
        if let Some((_, inode)) = self.inodes.remove_if(&ino.0, |_, inode| inode.lookups == 0) {
            self.paths
                .remove_if(&inode.path.normalized_components(), |_, known| {
                    *known == ino.0
                });
        }
    }

    pub(super) fn unlink(&self, path: &VfsPathBuf) {
        self.paths.remove(&path.normalized_components());
    }

    pub(super) fn rename(&self, source: &VfsPathBuf, target: &VfsPathBuf) {
        let from = source.normalized_components();
        let to = target.normalized_components();
        self.paths.retain(|key, _| !key.starts_with(&to));
        let moved = self
            .paths
            .iter()
            .filter(|entry| entry.key().starts_with(&from))
            .map(|entry| entry.key().clone())
            .collect::<Vec<_>>();
        for key in moved {
            let Some((key, ino)) = self.paths.remove(&key) else {
                continue;
            };
            let Some(mut inode) = self.inodes.get_mut(&ino) else {
                continue;
            };
            let mut units = target.as_slice().to_vec();
            for component in inode.path.components().skip(from.len()) {
                units.push(b'/');
                units.extend_from_slice(component);
            }
            if let Ok(path) = VfsPathBuf::from_units(units) {
                inode.path = path;
            }
            drop(inode);
            self.paths
                .insert([to.as_slice(), &key[from.len()..]].concat(), ino);
        }
    }
}
