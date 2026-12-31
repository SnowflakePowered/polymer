use super::super::{
    FinalizationReason, ManagedResourceLease, ResourceLease, namespace_file::NamespaceFile,
};
use crate::{
    DirectoryNode, Metadata, Node, OpenOptions, Permissions, VfsComponent, VfsError, VfsPathBuf,
    VfsPathUnit, VfsResult, Volume,
};
use dashmap::DashMap;
use parking_lot::Mutex;
use std::{collections::HashMap, sync::Arc};

pub(super) type NormalizedPath = Vec<Vec<VfsPathUnit>>;

pub(super) struct MaterializedResources {
    pub(super) expanded: Option<crate::CompiledFilesystem>,
    pub(super) volumes: HashMap<usize, Arc<dyn Volume>>,
    pub(super) files: DashMap<usize, Arc<NamespaceFile>>,
    pub(super) storage_mounts: DashMap<NormalizedPath, MaterializedStorageMount>,
    pub(super) tree: Mutex<TreeFileCache>,
    pub(super) lifecycle: Mutex<Lifecycle>,
}

pub(super) struct TreeFileCache {
    pub(super) files: HashMap<NormalizedPath, Arc<NamespaceFile>>,
    pub(super) mutations: Vec<NormalizedPath>,
    pub(super) generation: u64,
}

pub(super) struct Lifecycle {
    pub(super) lease: Option<ManagedResourceLease>,
    pub(super) reason: Option<FinalizationReason>,
}

impl TreeFileCache {
    pub(super) fn forget(&mut self, prefixes: &[NormalizedPath]) {
        self.files
            .retain(|path, _| !prefixes.iter().any(|prefix| path.starts_with(prefix)));
        self.generation = self.generation.wrapping_add(1);
    }
}

pub(super) struct MutationGuard<'a> {
    tree: &'a Mutex<TreeFileCache>,
    prefixes: Vec<NormalizedPath>,
}

impl<'a> MutationGuard<'a> {
    pub(super) fn enter(tree: &'a Mutex<TreeFileCache>, paths: &[&VfsPathBuf]) -> Self {
        let prefixes = paths
            .iter()
            .map(|path| path.normalized_components())
            .collect::<Vec<_>>();
        {
            let mut cache = tree.lock();
            cache.forget(&prefixes);
            cache.mutations.extend(prefixes.iter().cloned());
        }
        Self { tree, prefixes }
    }
}

impl Drop for MutationGuard<'_> {
    fn drop(&mut self) {
        let mut cache = self.tree.lock();
        for prefix in &self.prefixes {
            if let Some(index) = cache.mutations.iter().position(|active| active == prefix) {
                cache.mutations.swap_remove(index);
            }
        }
        cache.forget(&self.prefixes);
    }
}

impl MaterializedResources {
    pub(super) fn finalize(&self, reason: FinalizationReason) -> VfsResult<()> {
        let mut lifecycle = self.lifecycle.lock();
        if lifecycle.lease.is_none() {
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
        if let Some(lease) = &lifecycle.lease {
            lease.finalize(reason)?;
            lifecycle.lease = None;
        }
        Ok(())
    }

    pub(super) fn is_finalized(&self) -> bool {
        self.lifecycle.lock().lease.is_none()
    }
}

impl ResourceLease for MaterializedResources {
    fn finalize(&self, reason: FinalizationReason) -> VfsResult<()> {
        MaterializedResources::finalize(self, reason)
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
    pub(super) fn directory(
        volume: Arc<dyn Volume>,
        source: &str,
        permissions: Permissions,
    ) -> VfsResult<Self> {
        let path = VfsPathBuf::new(format!("/{source}"))?;
        if path == VfsPathBuf::root() {
            return Err(VfsError::Unsupported(
                "expected a relative directory".into(),
            ));
        }
        let mut parent = volume.root()?;
        for part in path.components() {
            let name = VfsComponent::from_validated(part.as_slice().to_vec());
            parent = match parent.lookup(&name)? {
                Some(Node::Directory(child)) => child,
                None if permissions.can_write() => parent.create_dir(&name)?,
                None => return Err(VfsError::NotFound(path.clone())),
                _ => return Err(VfsError::NotDirectory(path.clone())),
            };
        }
        Ok(Self {
            node: Node::Directory(parent),
            namespace_file: None,
            volume: Some(volume),
            relative: path,
        })
    }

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

    pub(super) fn metadata(&self) -> VfsResult<Metadata> {
        match (&self.node, &self.volume) {
            (Node::SyntheticDirectory, Some(_)) => {
                Ok(Metadata::directory(!self.permissions.can_write()))
            }
            (node, _) => node.metadata(),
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
