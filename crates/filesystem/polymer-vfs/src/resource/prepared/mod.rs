mod state;

use super::{
    FinalizationReason, MaterializationScope, Resource, namespace_file::NamespaceFile,
    retry::FinalizationRetry,
};
use crate::{
    BindingKind, CompiledFilesystem, CreateOptions, DirectoryEntry, DirectoryNode, FileKind,
    FileNode, Metadata, MetadataChanges, Node, OpenFile, OpenOptions, Permissions, RemoveKind,
    VfsComponent, VfsError, VfsPath, VfsPathBuf, VfsPathUnit, VfsResult, Volume,
    backends::MemoryFile,
};
use parking_lot::Mutex;
use state::{
    Lifecycle, MaterializedResources, MaterializedStorageMount, MutationGuard, ResolvedNode,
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
        self.materialized
            .get()
            .and_then(|res| res.expanded.as_ref())
            .unwrap_or(&self.compiled)
    }

    pub fn materialize(&self) -> VfsResult<()> {
        let _materializing = self.materializing.lock();
        if self.materialized.get().is_some() {
            return Ok(());
        }
        let mut volumes = HashMap::new();
        let mut files = HashMap::new();
        let mut storage_mounts = HashMap::new();
        let mut directories = HashMap::new();
        let mut scope = MaterializationScope::new()?;
        for binding in self.compiled().bindings() {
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
        for binding in self.compiled().bindings() {
            let BindingKind::Storage {
                resource,
                codec,
                directory: None,
            } = binding.kind()
            else {
                continue;
            };
            let volume = volumes
                .get(&resource.key())
                .cloned()
                .ok_or(VfsError::StaleNode)?;
            let mount = match volume.mount(codec.clone())? {
                crate::StorageMount::Node(node) => {
                    MaterializedStorageMount::new(node, volume, codec.as_ref().map(|c| c.name()))?
                }
                crate::StorageMount::Directories {
                    volume: mapped,
                    paths,
                } => {
                    let volume = mapped.unwrap_or(volume);
                    volumes.insert(resource.key(), volume.clone());
                    directories.insert(resource.key(), paths);
                    MaterializedStorageMount::new(Node::Directory(volume.root()?), volume, None)?
                }
            };
            storage_mounts.insert(binding.at().normalized_components(), mount);
        }
        let expanded = self.compiled.with_directories(&directories)?;
        if let Some(fs) = &expanded {
            for binding in fs.bindings() {
                let BindingKind::Storage {
                    resource,
                    directory: Some(source),
                    ..
                } = binding.kind()
                else {
                    continue;
                };
                let volume = volumes
                    .get(&resource.key())
                    .cloned()
                    .ok_or(VfsError::StaleNode)?;
                let mount =
                    MaterializedStorageMount::directory(volume, source, binding.permissions())?;
                storage_mounts.insert(binding.at().normalized_components(), mount);
            }
        }
        let resources = MaterializedResources {
            expanded,
            volumes,
            files: files.into_iter().collect(),
            storage_mounts: storage_mounts.into_iter().collect(),
            tree: Mutex::new(TreeFileCache {
                files: HashMap::new(),
                mutations: Vec::new(),
                generation: 0,
            }),
            lifecycle: Mutex::new(Lifecycle {
                lease: Some(scope.into_lease()),
                reason: None,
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

    pub fn replace_mounted_file(&self, path: &VfsPathBuf, contents: Vec<u8>) -> VfsResult<()> {
        self.materialize()?;
        let binding = self
            .compiled()
            .exact_binding(path)
            .ok_or_else(|| VfsError::NotFound(path.clone()))?;
        let BindingKind::File(resource) = binding.kind() else {
            return Err(VfsError::Unsupported(format!(
                "{} is not a direct file mount",
                path.to_string_lossy()
            )));
        };
        let backend: Arc<dyn FileNode> = Arc::new(MemoryFile::from_bytes(
            contents,
            binding.permissions().can_write(),
        ));
        self.resources()?
            .files
            .insert(resource.key(), Arc::new(NamespaceFile::new(backend)));
        Ok(())
    }

    pub fn metadata(&self, path: &VfsPathBuf) -> VfsResult<Metadata> {
        self.resolve_node(path)?.metadata()
    }

    #[cfg(unix)]
    pub fn unix_mode(&self, path: &VfsPathBuf, metadata: &Metadata) -> u16 {
        let permissions = self
            .compiled()
            .resolve(path)
            .map(|binding| binding.permissions());
        let readable = permissions.is_none_or(|p| p.can_read());
        let writable = !metadata.readonly && permissions.is_some_and(|p| p.can_write());
        let executable =
            metadata.kind == FileKind::Directory || permissions.is_some_and(|p| p.can_execute());
        (u16::from(readable) * 0o444)
            | (u16::from(writable) * 0o222)
            | (u16::from(executable) * 0o111)
    }

    #[cfg(unix)]
    pub fn immutable(&self, path: &VfsPathBuf, kind: FileKind) -> bool {
        use super::ResourceOrigin;
        self.compiled().resolve(path).is_some_and(|binding| {
            !binding.permissions().can_write()
                && matches!(
                    binding.kind().origin(),
                    ResourceOrigin::Cache(_)
                        | ResourceOrigin::Package(_)
                        | ResourceOrigin::Asar(_)
                        | ResourceOrigin::Mod(_)
                        | ResourceOrigin::HostFile
                )
        }) && (kind != FileKind::Directory || !self.compiled().has_descendant(path))
    }

    #[cfg(unix)]
    pub fn mount_symlink_target(&self, path: &VfsPathBuf) -> VfsResult<Option<std::path::PathBuf>> {
        let Some(binding) = self.compiled().exact_binding(path) else {
            return Ok(None);
        };
        if self.compiled().has_descendant(path) {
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

    #[allow(clippy::type_complexity)]
    pub fn open_with_metadata(
        &self,
        path: &VfsPathBuf,
        options: OpenOptions,
    ) -> VfsResult<(Metadata, Option<Box<dyn OpenFile>>, Permissions)> {
        let resolved = self.resolve_node(path)?;
        resolved.require_open(path, options)?;
        if let Node::File(file) = &resolved.node {
            let handle = file.open(options)?;
            return Ok((handle.metadata()?, Some(handle), resolved.permissions));
        }
        Ok((resolved.metadata()?, None, resolved.permissions))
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
                    entries.insert(entry.name.normalized(), entry);
                }
            }
        }
        for (name, _) in self.compiled().mount_children(path) {
            let child_path = path.as_path().join(&name);
            let metadata = self.resolve_node(&child_path)?.metadata()?;
            entries.insert(name.normalized(), DirectoryEntry { name, metadata });
        }
        Ok(entries.into_values().collect())
    }

    pub fn create_file(&self, path: &VfsPathBuf, options: CreateOptions) -> VfsResult<()> {
        if self.compiled().is_mount_point(path) {
            return Err(VfsError::AlreadyExists(path.clone()));
        }
        let generation = self.generation()?;
        let parent = self.writable_parent(path)?;
        let file = parent.directory.create_file(&parent.name, options)?;
        self.remember_tree_file(path, file, generation)?;
        Ok(())
    }

    pub fn create_dir(&self, path: &VfsPathBuf) -> VfsResult<()> {
        if self.compiled().is_mount_point(path) {
            return Err(VfsError::AlreadyExists(path.clone()));
        }
        let parent = self.writable_parent(path)?;
        parent.directory.create_dir(&parent.name)?;
        Ok(())
    }

    pub fn remove(&self, path: &VfsPathBuf, kind: RemoveKind) -> VfsResult<()> {
        self.validate_remove(path, kind)?;
        let parent = self.writable_parent(path)?;
        let _guard = MutationGuard::enter(&self.resources()?.tree, &[path]);
        parent.directory.remove(&parent.name, kind)
    }

    pub fn validate_remove(&self, path: &VfsPathBuf, kind: RemoveKind) -> VfsResult<()> {
        if self.compiled().is_mount_point(path) || self.compiled().has_descendant(path) {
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
            (Node::File(_), FileKind::File) => Ok(()),
            (Node::File(_), FileKind::Directory) => Err(VfsError::NotDirectory(path.clone())),
            (Node::Directory(_) | Node::SyntheticDirectory, FileKind::File) => {
                Err(VfsError::IsDirectory(path.clone()))
            }
            (Node::Directory(directory), FileKind::Directory) => {
                if let Some(entry) = directory.read_dir()?.next() {
                    entry?;
                    Err(VfsError::DirectoryNotEmpty(path.clone()))
                } else {
                    Ok(())
                }
            }
            (Node::SyntheticDirectory, FileKind::Directory) => {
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
        let source_is_mount = self.compiled().is_mount_point(source);
        let target_is_mount = self.compiled().is_mount_point(target);
        if replace_if_exists && !source_is_mount && target_is_mount {
            return self.adopt_source_node(source, target);
        }
        if source_is_mount && !target_is_mount && !self.compiled().has_descendant(target) {
            return self.vacate_mounted_file(source, target, replace_if_exists);
        }
        if source_is_mount
            || self.compiled().has_descendant(source)
            || target_is_mount
            || self.compiled().has_descendant(target)
        {
            return Err(VfsError::Unsupported(
                "mounted nodes cannot be renamed or replaced".into(),
            ));
        }
        let source_parent = self.writable_parent(source)?;
        let target_parent = self.writable_parent(target)?;
        if !Arc::ptr_eq(&source_parent.volume, &target_parent.volume) {
            return Err(VfsError::CrossDevice);
        }
        let _guard = MutationGuard::enter(&self.resources()?.tree, &[source, target]);
        if replace_if_exists {
            source_parent.volume.replace(
                source_parent.child_relative.as_path(),
                target_parent.child_relative.as_path(),
            )
        } else {
            source_parent.volume.rename(
                source_parent.child_relative.as_path(),
                target_parent.child_relative.as_path(),
            )
        }
    }

    /**
     * Renames a mounted file the way a program that backs it up before rewriting it expects: its contents move
     * to `target` as a new file, and the mount, which cannot move, is left empty for the rewrite.
     */
    fn vacate_mounted_file(
        &self,
        source: &VfsPathBuf,
        target: &VfsPathBuf,
        replace_if_exists: bool,
    ) -> VfsResult<()> {
        let mounted = self.open(
            source,
            OpenOptions {
                read: true,
                write: true,
                truncate: false,
            },
        )?;
        if !matches!(mounted.metadata()?.kind, FileKind::File) {
            return Err(VfsError::IsDirectory(source.clone()));
        }
        match self.create_file(
            target,
            CreateOptions {
                exclusive: !replace_if_exists,
            },
        ) {
            Err(VfsError::AlreadyExists(_)) if replace_if_exists => {}
            result => result?,
        }
        let copy = self.open(
            target,
            OpenOptions {
                read: false,
                write: true,
                truncate: true,
            },
        )?;
        let mut buffer = vec![0; 64 * 1024];
        let mut offset = 0;
        loop {
            let read = mounted.read(offset, &mut buffer)?;
            if read == 0 {
                break;
            }
            let mut written = 0;
            while written < read {
                written += copy.write(offset + written as u64, &buffer[written..read])?;
            }
            offset += read as u64;
        }
        copy.sync()?;
        mounted.truncate(0)?;
        mounted.flush()
    }

    fn adopt_source_node(&self, source: &VfsPathBuf, target: &VfsPathBuf) -> VfsResult<()> {
        if self.compiled().has_descendant(source) || self.compiled().has_descendant(target) {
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
            .compiled()
            .exact_binding(target)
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
        resources
            .tree
            .lock()
            .files
            .remove(&source.normalized_components());
        match target_binding.kind() {
            BindingKind::File(resource) => {
                resources.files.insert(resource.key(), source_file);
            }
            BindingKind::Storage { .. } => {
                let mut mounted = resources
                    .storage_mounts
                    .get_mut(&target.normalized_components())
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
        if self.compiled().resolve(path).is_some_and(|binding| {
            matches!(binding.kind().origin(), super::ResourceOrigin::Overlay)
        }) {
            return Ok(Arc::new(NamespaceFile::new(backend)));
        }
        let key = path.normalized_components();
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

    fn writable_parent(&self, path: &VfsPathBuf) -> VfsResult<WritableParent> {
        let parent_path = path
            .parent()
            .ok_or_else(|| VfsError::Unsupported("the namespace root cannot be mutated".into()))?;
        let name = path
            .as_path()
            .file_name_component()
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
        for component in relative.component_iter() {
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
        let Some(binding) = self.compiled().resolve(path) else {
            return if path.as_path().is_root() || self.compiled().has_descendant(path) {
                Ok(ResolvedNode::synthetic())
            } else {
                Err(VfsError::NotFound(path.clone()))
            };
        };
        let generation = self.generation()?;
        let permissions = binding.permissions();
        let relative_components: Vec<VfsComponent> = path
            .as_path()
            .component_iter()
            .skip(binding.depth())
            .collect();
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
                self.resolve_in_mount(
                    path,
                    root,
                    VfsPathBuf::root(),
                    relative_components,
                    Some(volume),
                    None,
                    permissions,
                    generation,
                )
            }
            BindingKind::Storage { .. } => {
                let mounted = self.materialized_storage_mount(binding.at())?;
                let preset_file = relative_components
                    .is_empty()
                    .then_some(mounted.namespace_file)
                    .flatten();
                self.resolve_in_mount(
                    path,
                    mounted.node,
                    mounted.relative,
                    relative_components,
                    mounted.volume,
                    preset_file,
                    permissions,
                    generation,
                )
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_in_mount(
        &self,
        path: &VfsPathBuf,
        root: Node,
        base_relative: VfsPathBuf,
        relative_components: Vec<VfsComponent>,
        volume: Option<Arc<dyn Volume>>,
        preset_file: Option<Arc<NamespaceFile>>,
        permissions: Permissions,
        generation: u64,
    ) -> VfsResult<ResolvedNode> {
        let (node, relative) =
            self.walk_relative(path, root, base_relative, relative_components)?;
        let Some(mut node) = node else {
            return Ok(match volume {
                Some(volume) => ResolvedNode::synthetic_in(volume, relative, permissions),
                None => ResolvedNode::synthetic(),
            });
        };
        let mut namespace_file = preset_file;
        if let Node::File(file) = node {
            let file = match namespace_file {
                Some(existing) => existing,
                None => self.remember_tree_file(path, file, generation)?,
            };
            node = Node::File(file.clone());
            namespace_file = Some(file);
        }
        let relative = volume.as_ref().map(|_| relative);
        Ok(ResolvedNode {
            node,
            namespace_file,
            volume,
            relative,
            permissions,
        })
    }

    fn walk_relative(
        &self,
        path: &VfsPathBuf,
        mut node: Node,
        mut relative: VfsPathBuf,
        components: Vec<VfsComponent>,
    ) -> VfsResult<(Option<Node>, VfsPathBuf)> {
        let mut components = components.into_iter();
        while let Some(component) = components.next() {
            relative = relative.as_path().join(&component);
            let Node::Directory(directory) = node else {
                return Err(VfsError::NotDirectory(path.clone()));
            };
            match directory.lookup(&component)? {
                Some(found) => node = found,
                None if self.compiled().has_descendant(path) => {
                    let relative = components.fold(relative, |parent, component| {
                        parent.as_path().join(&component)
                    });
                    return Ok((None, relative));
                }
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
            .get(&at.normalized_components())
            .map(|mounted| mounted.clone())
            .ok_or(VfsError::StaleNode)
    }
}

impl Drop for PreparedFilesystem {
    fn drop(&mut self) {
        let Some(resources) = self.materialized.take() else {
            return;
        };
        if !resources.is_finalized() && resources.finalize(FinalizationReason::Cancelled).is_err() {
            FinalizationRetry::retain(resources);
        }
    }
}
