use super::super::{
    FinalizationReason, ManagedResourceLease, ResourceLease, namespace_file::NamespaceFile,
    retry::FinalizationRetry,
};
use crate::{
    DirectoryNode, Node, OpenOptions, Permissions, VfsComponent, VfsError, VfsPathBuf, VfsPathUnit,
    VfsResult, Volume,
};
use dashmap::DashMap;
use parking_lot::Mutex;
use std::{collections::HashMap, sync::Arc};

pub(super) type NormalizedPath = Vec<Vec<VfsPathUnit>>;

pub(super) struct MaterializedResources {
    pub(super) volumes: HashMap<usize, Arc<dyn Volume>>,
    pub(super) files: DashMap<usize, Arc<NamespaceFile>>,
    pub(super) storage_mounts: DashMap<NormalizedPath, MaterializedStorageMount>,
    pub(super) tree: Mutex<TreeFileCache>,
    pub(super) lifecycle: Mutex<Lifecycle>,
}

/// Files resolved inside tree and storage mounts, fenced against in-flight
/// namespace mutations as modelled by `NamespaceRename.tla`.
pub(super) struct TreeFileCache {
    pub(super) files: HashMap<NormalizedPath, Arc<NamespaceFile>>,
    pub(super) mutations: Vec<NormalizedPath>,
    pub(super) generation: u64,
}

pub(super) struct Lifecycle {
    pub(super) leases: Vec<ManagedResourceLease>,
    pub(super) finalized: bool,
    pub(super) reason: Option<FinalizationReason>,
    pub(super) retry: Option<FinalizationRetry>,
}

impl TreeFileCache {
    pub(super) fn forget(&mut self, prefixes: &[NormalizedPath]) {
        self.files
            .retain(|path, _| !prefixes.iter().any(|prefix| path.starts_with(prefix)));
        self.generation = self.generation.wrapping_add(1);
    }
}

impl MaterializedResources {
    pub(super) fn finalize(&self, reason: FinalizationReason) -> VfsResult<()> {
        let mut lifecycle = self.lifecycle.lock();
        if lifecycle.finalized {
            return Ok(());
        }
        let reason = *lifecycle.reason.get_or_insert(reason);
        if reason != FinalizationReason::LaunchFailed {
            for file in self.files.iter() {
                file.finalize_adoption()?;
            }
            for file in self.tree.lock().files.values() {
                file.finalize_adoption()?;
            }
        }
        while let Some(lease) = lifecycle.leases.last() {
            lease.finalize(reason)?;
            lifecycle.leases.pop();
        }
        lifecycle.finalized = true;
        Ok(())
    }
}

pub(super) struct FinalizingResources(pub(super) MaterializedResources);

impl ResourceLease for FinalizingResources {
    fn finalize(&self, reason: FinalizationReason) -> VfsResult<()> {
        self.0.finalize(reason)
    }
}

#[derive(Clone)]
pub(super) struct MaterializedStorageMount {
    pub(super) node: Node,
    pub(super) namespace_file: Option<Arc<NamespaceFile>>,
    pub(super) volume: Option<Arc<dyn Volume>>,
    pub(super) relative: VfsPathBuf,
}

impl MaterializedStorageMount {
    pub(super) fn new(
        mounted: Node,
        source: Arc<dyn Volume>,
        format: Option<&str>,
    ) -> VfsResult<Self> {
        let relative = match format {
            Some(format) => VfsPathBuf::new(format!("/{format}"))?,
            None => VfsPathBuf::root(),
        };
        Ok(match mounted {
            Node::File(file) => {
                let file = Arc::new(NamespaceFile::new(file));
                Self {
                    node: Node::File(file.clone()),
                    namespace_file: Some(file),
                    volume: None,
                    relative,
                }
            }
            node @ Node::Directory(_) => Self {
                node,
                namespace_file: None,
                volume: Some(source),
                relative,
            },
            Node::SyntheticDirectory => Self {
                node: Node::SyntheticDirectory,
                namespace_file: None,
                volume: None,
                relative,
            },
        })
    }
}

pub(super) struct WritableParent {
    pub(super) volume: Arc<dyn Volume>,
    pub(super) directory: Arc<dyn DirectoryNode>,
    pub(super) name: VfsComponent,
    pub(super) child_relative: VfsPathBuf,
}

pub(super) struct ResolvedNode {
    pub(super) node: Node,
    pub(super) namespace_file: Option<Arc<NamespaceFile>>,
    pub(super) volume: Option<Arc<dyn Volume>>,
    pub(super) relative: Option<VfsPathBuf>,
    pub(super) permissions: Permissions,
}

impl ResolvedNode {
    pub(super) fn synthetic() -> Self {
        Self {
            node: Node::SyntheticDirectory,
            namespace_file: None,
            volume: None,
            relative: None,
            permissions: Permissions::ALL,
        }
    }

    pub(super) fn synthetic_in(
        volume: Arc<dyn Volume>,
        relative: VfsPathBuf,
        permissions: Permissions,
    ) -> Self {
        Self {
            node: Node::SyntheticDirectory,
            namespace_file: None,
            volume: Some(volume),
            relative: Some(relative),
            permissions,
        }
    }

    pub(super) fn require_open(&self, path: &VfsPathBuf, options: OpenOptions) -> VfsResult<()> {
        if (options.read && !self.permissions.can_read())
            || ((options.write || options.truncate) && !self.permissions.can_write())
        {
            return Err(VfsError::PermissionDenied(path.clone()));
        }
        Ok(())
    }
}
