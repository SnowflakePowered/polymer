mod state;

use super::{
    FinalizationReason, MaterializationScope, Resource, namespace_file::NamespaceFile,
    retry::FinalizationRetry,
};
use crate::{
    BindingKind, CompiledFilesystem, CreateOptions, DirectoryEntry, DirectoryNode, FileKind,
    FileNode, MemoryFileFactory, Metadata, MetadataChanges, Node, OpenFile, OpenOptions,
    Permissions, RemoveKind, ResourceFactory, Timestamps, VfsComponent, VfsError, VfsPath,
    VfsPathBuf, VfsPathUnit, VfsResult, Volume,
};
use parking_lot::Mutex;
use state::{
    FinalizingResources, Lifecycle, MaterializedResources, MaterializedStorageMount, ResolvedNode,
    TreeFileCache, WritableParent,
};
use std::{
    collections::{HashMap, hash_map::Entry},
    sync::{Arc, OnceLock},
};

pub struct PreparedFilesystem {
    compiled: CompiledFilesystem,
    materialized: OnceLock<MaterializedResources>,
    materializing: Mutex<()>,
}

impl PreparedFilesystem {
    pub(crate) fn new(compiled: CompiledFilesystem) -> Self {
        Self {
            compiled,
            materialized: OnceLock::new(),
            materializing: Mutex::new(()),
        }
    }

    pub fn compiled(&self) -> &CompiledFilesystem {
        &self.compiled
    }

    pub fn materialize(&self) -> VfsResult<()> {
        let _materializing = self.materializing.lock();
        if self.materialized.get().is_some() {
            return Ok(());
        }
        let retry = FinalizationRetry::reserve()?;
        let mut volumes = HashMap::new();
        let mut files = HashMap::new();
        let mut storage_mounts = HashMap::new();
        let mut scope = MaterializationScope::new()?;
        for binding in self.compiled.bindings() {
            match binding.kind() {
                BindingKind::Tree(resource) | BindingKind::Storage { resource, .. } => {
                    if let Entry::Vacant(entry) = volumes.entry(resource.key()) {
                        entry.insert(resource.materialize_in(&mut scope)?);
                    }
                }
                BindingKind::File(resource) => {
                    if let Entry::Vacant(entry) = files.entry(resource.key()) {
                        let backend = resource.materialize_in(&mut scope)?;
                        entry.insert(Arc::new(NamespaceFile::new(backend)));
                    }
                }
            }
        }
        for binding in self.compiled.bindings() {
            let BindingKind::Storage { resource, format } = binding.kind() else {
                continue;
            };
            let volume = volumes
                .get(&resource.key())
                .cloned()
                .ok_or(VfsError::StaleNode)?;
            let mounted = volume.mount(format.as_deref())?;
            storage_mounts.insert(
                binding.at().normalized_components()?,
                MaterializedStorageMount::new(mounted, volume, format.as_deref())?,
            );
        }
        let resources = MaterializedResources {
            volumes,
            files: files.into_iter().collect(),
            storage_mounts: storage_mounts.into_iter().collect(),
            tree: Mutex::new(TreeFileCache {
                files: HashMap::new(),
                mutations: Vec::new(),
                generation: 0,
            }),
            lifecycle: Mutex::new(Lifecycle {
                leases: vec![scope.into_lease()],
                finalized: false,
                reason: None,
                retry: Some(retry),
            }),
        };
        if self.materialized.set(resources).is_err() {
            unreachable!("materialization is serialized");
        }
        Ok(())
    }

    pub fn finalize(&self, reason: FinalizationReason) -> VfsResult<()> {
        match self.materialized.get() {
            Some(resources) => resources.finalize(reason),
            None => Ok(()),
        }
    }

    /// Atomically changes the file backing an existing direct file mount.
    /// Namespace lookups after this call see the replacement, while handles
    /// opened before it retain their original file object.
    pub fn replace_mounted_file(&self, path: &VfsPathBuf, contents: Vec<u8>) -> VfsResult<()> {
        self.materialize()?;
        let binding = self
            .compiled
            .resolve(path)?
            .filter(|binding| binding.at() == path)
            .ok_or_else(|| VfsError::NotFound(path.clone()))?;
        let BindingKind::File(resource) = binding.kind() else {
            return Err(VfsError::Unsupported(format!(
                "{} is not a direct file mount",
                path.to_string_lossy()
            )));
        };
        let factory = if binding.permissions().can_write() {
            MemoryFileFactory::writable(contents)
        } else {
            MemoryFileFactory::immutable(contents)
        };
        let replacement = factory.materialize()?;
        let resources = self.resources()?;
        resources.lifecycle.lock().leases.push(replacement.lease);
        resources.files.insert(
            resource.key(),
            Arc::new(NamespaceFile::new(replacement.backend)),
        );
        Ok(())
    }

    pub fn metadata(&self, path: &VfsPathBuf) -> VfsResult<Metadata> {
        self.resolve_node(path)?.node.metadata()
    }

    #[cfg(target_os = "macos")]
    pub fn mount_symlink_target(&self, path: &VfsPathBuf) -> VfsResult<Option<std::path::PathBuf>> {
        let Some(binding) = self.compiled.resolve(path)? else {
            return Ok(None);
        };
        if binding.at() != path || self.compiled.has_descendant(path)? {
            return Ok(None);
        }
        let BindingKind::Tree(resource) = binding.kind() else {
            return Ok(None);
        };
        let volume = self.materialized_volume(resource)?;
        Ok(volume.symlink_target().map(std::path::Path::to_path_buf))
    }

    pub fn set_metadata(&self, path: &VfsPathBuf, changes: MetadataChanges) -> VfsResult<()> {
        let resolved = self.resolve_node(path)?;
        if !resolved.permissions.can_write() {
            return Err(VfsError::PermissionDenied(path.clone()));
        }
        match resolved.node {
            Node::File(file) => file.set_metadata(changes),
            Node::Directory(directory) => directory.set_metadata(changes),
            Node::SyntheticDirectory => Err(VfsError::PermissionDenied(path.clone())),
        }
    }

    pub fn open(&self, path: &VfsPathBuf, options: OpenOptions) -> VfsResult<Box<dyn OpenFile>> {
        let resolved = self.resolve_node(path)?;
        resolved.require_open(path, options)?;
        match resolved.node {
            Node::File(file) => file.open(options),
            Node::Directory(_) | Node::SyntheticDirectory => {
                Err(VfsError::IsDirectory(path.clone()))
            }
        }
    }

    /// Resolves a namespace path once and returns both its metadata and, for files,
    /// an open handle. Files report metadata through the captured handle so callers
    /// do not have to repeat the namespace walk after opening.
    #[allow(clippy::type_complexity)]
    pub fn open_with_metadata(
        &self,
        path: &VfsPathBuf,
        options: OpenOptions,
    ) -> VfsResult<(Metadata, Option<Box<dyn OpenFile>>, Permissions)> {
        let resolved = self.resolve_node(path)?;
        resolved.require_open(path, options)?;
        let permissions = resolved.permissions;
        match resolved.node {
            Node::File(file) => {
                let handle = file.open(options)?;
                let metadata = handle.metadata()?;
                Ok((metadata, Some(handle), permissions))
            }
            Node::Directory(directory) => Ok((directory.metadata()?, None, permissions)),
            Node::SyntheticDirectory => Ok((
                Metadata {
                    kind: FileKind::Directory,
                    len: 0,
                    readonly: true,
                    sparse: false,
                    timestamps: Timestamps::default(),
                },
                None,
                permissions,
            )),
        }
    }

    pub fn read_dir(&self, path: &VfsPathBuf) -> VfsResult<Vec<DirectoryEntry>> {
        let resolved = self.resolve_node(path)?;
        if !resolved.permissions.can_read() || !resolved.permissions.can_execute() {
            return Err(VfsError::PermissionDenied(path.clone()));
        }
        let mut entries = std::collections::BTreeMap::<Vec<VfsPathUnit>, DirectoryEntry>::new();
        match resolved.node {
            Node::SyntheticDirectory => {}
            Node::File(_) => return Err(VfsError::NotDirectory(path.clone())),
            Node::Directory(directory) => {
                for entry in directory.read_dir()? {
                    let entry = entry?;
                    entries.insert(entry.name.normalized()?, entry);
                }
            }
        }
        for (name, _) in self.compiled.mount_children(path)? {
            let child_path = path.as_path().join(&name);
            let node = self.resolve_node(&child_path)?.node;
            let metadata = node.metadata()?;
            entries.insert(name.normalized()?, DirectoryEntry { name, metadata });
        }
        Ok(entries.into_values().collect())
    }

    pub fn create_file(&self, path: &VfsPathBuf, options: CreateOptions) -> VfsResult<()> {
        if self.compiled.is_mount_point(path)? {
            return Err(VfsError::AlreadyExists(path.clone()));
        }
        let generation = self.generation()?;
        let parent = self.writable_parent(path)?;
        let file = parent.directory.create_file(&parent.name, options)?;
        self.remember_tree_file(path, file, generation)?;
        Ok(())
    }

    pub fn create_dir(&self, path: &VfsPathBuf) -> VfsResult<()> {
        if self.compiled.is_mount_point(path)? {
            return Err(VfsError::AlreadyExists(path.clone()));
        }
        let parent = self.writable_parent(path)?;
        parent.directory.create_dir(&parent.name)?;
        Ok(())
    }

    pub fn remove(&self, path: &VfsPathBuf, kind: RemoveKind) -> VfsResult<()> {
        self.validate_remove(path, kind)?;
        let parent = self.writable_parent(path)?;
        self.begin_mutation(&[path])?;
        let removed = parent.directory.remove(&parent.name, kind);
        self.end_mutation(&[path])?;
        removed
    }

    pub fn validate_remove(&self, path: &VfsPathBuf, kind: RemoveKind) -> VfsResult<()> {
        if self.compiled.is_mount_point(path)? || self.compiled.has_descendant(path)? {
            return Err(VfsError::Unsupported(
                "mounted nodes cannot be removed".into(),
            ));
        }
        let parent = self.writable_parent(path)?;
        let node = parent
            .directory
            .lookup(&parent.name)?
            .ok_or_else(|| VfsError::NotFound(path.clone()))?;
        match (node, kind) {
            (Node::File(_), RemoveKind::File) => Ok(()),
            (Node::File(_), RemoveKind::Directory) => Err(VfsError::NotDirectory(path.clone())),
            (Node::Directory(_), RemoveKind::File)
            | (Node::SyntheticDirectory, RemoveKind::File) => {
                Err(VfsError::IsDirectory(path.clone()))
            }
            (Node::Directory(directory), RemoveKind::Directory) => {
                if let Some(entry) = directory.read_dir()?.next() {
                    entry?;
                    Err(VfsError::DirectoryNotEmpty(path.clone()))
                } else {
                    Ok(())
                }
            }
            (Node::SyntheticDirectory, RemoveKind::Directory) => {
                Err(VfsError::PermissionDenied(path.clone()))
            }
        }
    }

    pub fn rename(&self, source: &VfsPathBuf, target: &VfsPathBuf) -> VfsResult<()> {
        self.rename_with_options(source, target, false)
    }

    pub fn rename_with_options(
        &self,
        source: &VfsPathBuf,
        target: &VfsPathBuf,
        replace_if_exists: bool,
    ) -> VfsResult<()> {
        let source_is_mount = self.compiled.is_mount_point(source)?;
        let target_is_mount = self.compiled.is_mount_point(target)?;
        if replace_if_exists && !source_is_mount && target_is_mount {
            return self.adopt_source_node(source, target);
        }
        if source_is_mount
            || self.compiled.has_descendant(source)?
            || target_is_mount
            || self.compiled.has_descendant(target)?
        {
            return Err(VfsError::Unsupported(
                "mounted nodes cannot be renamed or replaced".into(),
            ));
        }
        let source_path = source.clone();
        let target_path = target.clone();
        let source = self.writable_parent(source)?;
        let target = self.writable_parent(target)?;
        if !Arc::ptr_eq(&source.volume, &target.volume) {
            return Err(VfsError::CrossDevice);
        }
        self.begin_mutation(&[&source_path, &target_path])?;
        let renamed = if replace_if_exists {
            source.volume.replace(
                source.child_relative.as_path(),
                target.child_relative.as_path(),
            )
        } else {
            source.volume.rename(
                source.child_relative.as_path(),
                target.child_relative.as_path(),
            )
        };
        self.end_mutation(&[&source_path, &target_path])?;
        renamed
    }

    fn adopt_source_node(&self, source: &VfsPathBuf, target: &VfsPathBuf) -> VfsResult<()> {
        if self.compiled.has_descendant(source)? || self.compiled.has_descendant(target)? {
            return Err(VfsError::Unsupported(
                "nodes containing mounts cannot be adopted".into(),
            ));
        }
        let source_node = self.resolve_node(source)?;
        if !matches!(&source_node.node, Node::File(_)) {
            return Err(VfsError::IsDirectory(source.clone()));
        }
        let source_file = source_node.namespace_file.ok_or(VfsError::StaleNode)?;
        let source_parent = self.writable_parent(source)?;

        let target_binding = self
            .compiled
            .resolve(target)?
            .filter(|binding| binding.at() == target)
            .ok_or_else(|| VfsError::NotFound(target.clone()))?;
        if !target_binding.permissions().can_write() {
            return Err(VfsError::PermissionDenied(target.clone()));
        }
        let target_node = self.resolve_node(target)?;
        if !matches!(target_node.node, Node::File(_)) {
            return Err(VfsError::IsDirectory(target.clone()));
        }
        let target_file = target_node.namespace_file.ok_or(VfsError::StaleNode)?;
        let adoption = source_file.prepare_adoption(&target_file)?;

        source_parent
            .volume
            .detach(source_parent.child_relative.as_path())?;
        source_file.install_adoption(adoption, &target_file);

        let resources = self.resources()?;
        let source_key = source.normalized_components()?;
        resources.tree.lock().files.remove(&source_key);
        match target_binding.kind() {
            BindingKind::File(resource) => {
                resources.files.insert(resource.key(), source_file);
            }
            BindingKind::Storage { .. } => {
                let mut mounted = resources
                    .storage_mounts
                    .get_mut(&target.normalized_components()?)
                    .ok_or(VfsError::StaleNode)?;
                mounted.node = Node::File(source_file.clone());
                mounted.namespace_file = Some(source_file);
                mounted.volume = None;
            }
            BindingKind::Tree(_) => {
                return Err(VfsError::IsDirectory(target.clone()));
            }
        }
        Ok(())
    }

    fn resources(&self) -> VfsResult<&MaterializedResources> {
        self.materialized.get().ok_or_else(|| {
            VfsError::Unsupported("filesystem has not been materialized by a host".into())
        })
    }

    fn generation(&self) -> VfsResult<u64> {
        Ok(self.resources()?.tree.lock().generation)
    }

    fn remember_tree_file(
        &self,
        path: &VfsPathBuf,
        backend: Arc<dyn FileNode>,
        generation: u64,
    ) -> VfsResult<Arc<NamespaceFile>> {
        let key = path.normalized_components()?;
        let mut tree = self.resources()?.tree.lock();
        if tree.generation != generation
            || tree.mutations.iter().any(|prefix| key.starts_with(prefix))
        {
            return Ok(Arc::new(NamespaceFile::new(backend)));
        }
        Ok(tree
            .files
            .entry(key)
            .or_insert_with(|| Arc::new(NamespaceFile::new(backend)))
            .clone())
    }

    fn begin_mutation(&self, paths: &[&VfsPathBuf]) -> VfsResult<()> {
        let prefixes = paths
            .iter()
            .map(|path| path.normalized_components())
            .collect::<VfsResult<Vec<_>>>()?;
        let mut tree = self.resources()?.tree.lock();
        tree.forget(&prefixes);
        tree.mutations.extend(prefixes);
        Ok(())
    }

    fn end_mutation(&self, paths: &[&VfsPathBuf]) -> VfsResult<()> {
        let prefixes = paths
            .iter()
            .map(|path| path.normalized_components())
            .collect::<VfsResult<Vec<_>>>()?;
        let mut tree = self.resources()?.tree.lock();
        for prefix in &prefixes {
            if let Some(index) = tree.mutations.iter().position(|active| active == prefix) {
                tree.mutations.swap_remove(index);
            }
        }
        tree.forget(&prefixes);
        Ok(())
    }

    fn writable_parent(&self, path: &VfsPathBuf) -> VfsResult<WritableParent> {
        let parent_path = path
            .parent()
            .ok_or_else(|| VfsError::Unsupported("the namespace root cannot be mutated".into()))?;
        let name = path
            .as_path()
            .file_name_component()?
            .ok_or_else(|| VfsError::Unsupported("the namespace root has no name".into()))?;
        let resolved = self.resolve_node(&parent_path)?;
        if !resolved.permissions.can_write() || !resolved.permissions.can_execute() {
            return Err(VfsError::PermissionDenied(parent_path));
        }
        let Some(volume) = resolved.volume else {
            return Err(match resolved.node {
                Node::SyntheticDirectory => VfsError::PermissionDenied(parent_path),
                _ => VfsError::NotDirectory(parent_path),
            });
        };
        let relative = resolved
            .relative
            .expect("volume nodes carry a mount-relative path");
        let directory = match resolved.node {
            Node::Directory(directory) => directory,
            Node::SyntheticDirectory => Self::materialize_directory(&volume, relative.as_path())?,
            Node::File(_) => return Err(VfsError::NotDirectory(parent_path)),
        };
        let child_relative = relative.as_path().join(&name);
        Ok(WritableParent {
            volume,
            directory,
            name,
            child_relative,
        })
    }

    fn materialize_directory(
        volume: &Arc<dyn Volume>,
        relative: &VfsPath,
    ) -> VfsResult<Arc<dyn DirectoryNode>> {
        let mut directory = volume.root()?;
        for component in relative.components() {
            let component = VfsComponent::from_units(crate::PathStr::as_slice(component).to_vec())?;
            directory = match directory.lookup(&component)? {
                Some(Node::Directory(directory)) => directory,
                Some(Node::File(_)) => return Err(VfsError::NotDirectory(relative.to_owned())),
                Some(Node::SyntheticDirectory) => return Err(VfsError::StaleNode),
                None => directory.create_dir(&component)?,
            };
        }
        Ok(directory)
    }

    fn resolve_node(&self, path: &VfsPathBuf) -> VfsResult<ResolvedNode> {
        let Some(binding) = self.compiled.resolve(path)? else {
            return if path == &VfsPathBuf::root() || self.compiled.has_descendant(path)? {
                Ok(ResolvedNode::synthetic())
            } else {
                Err(VfsError::NotFound(path.clone()))
            };
        };
        let generation = self.generation()?;
        let permissions = binding.permissions();
        let relative_components = path
            .components()
            .skip(binding.depth())
            .map(|component| VfsComponent::from_units(crate::PathStr::as_slice(component).to_vec()))
            .collect::<VfsResult<Vec<_>>>()?;
        if !relative_components.is_empty() && !permissions.can_execute() {
            return Err(VfsError::PermissionDenied(path.clone()));
        }
        match binding.kind() {
            BindingKind::File(resource) => {
                if !relative_components.is_empty() {
                    return Err(VfsError::NotDirectory(binding.at().clone()));
                }
                let file = self.materialized_file(resource)?;
                Ok(ResolvedNode {
                    node: Node::File(file.clone()),
                    namespace_file: Some(file),
                    volume: None,
                    relative: None,
                    permissions,
                })
            }
            BindingKind::Tree(resource) => {
                let volume = self.materialized_volume(resource)?;
                let root = Node::Directory(volume.root()?);
                let (node, relative) = match self.walk_relative(
                    path,
                    root,
                    VfsPathBuf::root(),
                    relative_components,
                )? {
                    (Some(node), relative) => (node, relative),
                    (None, relative) => {
                        return Ok(ResolvedNode::synthetic_in(volume, relative, permissions));
                    }
                };
                let (node, namespace_file) = match node {
                    Node::File(file) => {
                        let file = self.remember_tree_file(path, file, generation)?;
                        (Node::File(file.clone()), Some(file))
                    }
                    node => (node, None),
                };
                Ok(ResolvedNode {
                    node,
                    namespace_file,
                    volume: Some(volume),
                    relative: Some(relative),
                    permissions,
                })
            }
            BindingKind::Storage { .. } => {
                let mounted = self.materialized_storage_mount(binding.at())?;
                let mut namespace_file = mounted.namespace_file.clone();
                if !relative_components.is_empty() {
                    namespace_file = None;
                }
                let (Some(mut node), relative) = self.walk_relative(
                    path,
                    mounted.node.clone(),
                    mounted.relative.clone(),
                    relative_components,
                )?
                else {
                    return Ok(ResolvedNode::synthetic());
                };
                if let Node::File(file) = node {
                    let file =
                        namespace_file.unwrap_or(self.remember_tree_file(path, file, generation)?);
                    node = Node::File(file.clone());
                    namespace_file = Some(file);
                }
                Ok(ResolvedNode {
                    node,
                    namespace_file,
                    volume: mounted.volume.clone(),
                    relative: mounted.volume.as_ref().map(|_| relative),
                    permissions,
                })
            }
        }
    }

    /// Walk `components` down from `node`, returning the node reached and its
    /// mount-relative path, or no node where a missing directory only holds mounts.
    fn walk_relative(
        &self,
        path: &VfsPathBuf,
        mut node: Node,
        mut relative: VfsPathBuf,
        components: Vec<VfsComponent>,
    ) -> VfsResult<(Option<Node>, VfsPathBuf)> {
        for component in components {
            relative = relative.as_path().join(&component);
            let Node::Directory(directory) = node else {
                return Err(VfsError::NotDirectory(path.clone()));
            };
            match directory.lookup(&component)? {
                Some(found) => node = found,
                None if self.compiled.has_descendant(path)? => return Ok((None, relative)),
                None => return Err(VfsError::NotFound(path.clone())),
            }
        }
        Ok((Some(node), relative))
    }

    fn materialized_volume(
        &self,
        resource: &Arc<Resource<dyn Volume>>,
    ) -> VfsResult<Arc<dyn Volume>> {
        self.resources()?
            .volumes
            .get(&resource.key())
            .cloned()
            .ok_or(VfsError::StaleNode)
    }

    fn materialized_file(
        &self,
        resource: &Arc<Resource<dyn FileNode>>,
    ) -> VfsResult<Arc<NamespaceFile>> {
        self.resources()?
            .files
            .get(&resource.key())
            .map(|file| file.clone())
            .ok_or(VfsError::StaleNode)
    }

    fn materialized_storage_mount(&self, at: &VfsPathBuf) -> VfsResult<MaterializedStorageMount> {
        self.resources()?
            .storage_mounts
            .get(&at.normalized_components()?)
            .map(|mounted| mounted.clone())
            .ok_or(VfsError::StaleNode)
    }
}

impl Drop for PreparedFilesystem {
    fn drop(&mut self) {
        let Some(resources) = self.materialized.take() else {
            return;
        };
        let retry = {
            let mut lifecycle = resources.lifecycle.lock();
            if lifecycle.finalized {
                return;
            }
            lifecycle
                .retry
                .take()
                .expect("reserved finalization worker")
        };
        retry.retain(FinalizingResources(resources));
    }
}
