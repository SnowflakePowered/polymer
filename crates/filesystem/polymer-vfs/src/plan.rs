use crate::{
    FileKind, FileNode, Permissions, PreparedFilesystem, Resource, ResourceOrigin,
    TempDirectoryFactory, VfsComponent, VfsError, VfsPathBuf, VfsPathUnit, VfsResult, Volume,
};
use polymer_consolestorage::FolderCodec;
use std::{
    collections::{BTreeMap, HashSet},
    fmt,
    sync::Arc,
};

/// A plugin codec for a storage mount. `name` tells apart mounts of one storage.
#[derive(Clone)]
pub struct StorageCodec {
    pub name: String,
    pub codec: Arc<dyn FolderCodec>,
}

impl fmt::Debug for StorageCodec {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StorageCodec")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug)]
pub enum BindingKind {
    Tree(Arc<Resource<dyn Volume>>),
    File(Arc<Resource<dyn FileNode>>),
    Storage {
        resource: Arc<Resource<dyn Volume>>,
        codec: Option<StorageCodec>,
        directory: Option<VfsPathBuf>,
    },
}

impl BindingKind {
    pub fn authority(&self) -> Permissions {
        match self {
            Self::Tree(resource) | Self::Storage { resource, .. } => resource.authority(),
            Self::File(resource) => resource.authority(),
        }
    }

    pub fn origin(&self) -> &ResourceOrigin {
        match self {
            Self::Tree(resource) | Self::Storage { resource, .. } => resource.origin(),
            Self::File(resource) => resource.origin(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct BindingSpec {
    at: VfsPathBuf,
    kind: BindingKind,
    permissions: Permissions,
}

impl BindingSpec {
    pub fn at(&self) -> &VfsPathBuf {
        &self.at
    }

    pub const fn permissions(&self) -> Permissions {
        self.permissions
    }

    pub fn kind(&self) -> &BindingKind {
        &self.kind
    }
}

#[derive(Debug, Default)]
pub struct FilesystemPlan {
    bindings: Vec<BindingSpec>,
}

impl FilesystemPlan {
    pub fn mount_tree(
        &mut self,
        at: VfsPathBuf,
        resource: Arc<Resource<dyn Volume>>,
        permissions: Permissions,
    ) {
        self.bindings.push(BindingSpec {
            at,
            kind: BindingKind::Tree(resource),
            permissions,
        });
    }

    pub fn mount_file(
        &mut self,
        at: VfsPathBuf,
        resource: Arc<Resource<dyn FileNode>>,
        permissions: Permissions,
    ) {
        self.bindings.push(BindingSpec {
            at,
            kind: BindingKind::File(resource),
            permissions,
        });
    }

    pub fn mount_storage(
        &mut self,
        at: VfsPathBuf,
        resource: Arc<Resource<dyn Volume>>,
        permissions: Permissions,
        codec: Option<StorageCodec>,
    ) {
        self.bindings.push(BindingSpec {
            at,
            kind: BindingKind::Storage {
                resource,
                codec,
                directory: None,
            },
            permissions,
        });
    }

    pub fn mount_directories(
        &mut self,
        at: VfsPathBuf,
        resource: Arc<Resource<dyn Volume>>,
        permissions: Permissions,
        directories: BTreeMap<String, String>,
    ) -> VfsResult<()> {
        let mut mappings = Vec::new();
        for (guest, source) in directories {
            let mut target = at.clone();
            for part in guest.split('/') {
                target = target.as_path().join(&VfsComponent::new(part)?);
            }
            let directory = VfsPathBuf::new(format!("/{source}"))?;
            if directory == VfsPathBuf::root() {
                return Err(VfsError::Unsupported(
                    "expected a relative directory".into(),
                ));
            }
            mappings.push(BindingSpec {
                at: target,
                kind: BindingKind::Storage {
                    resource: resource.clone(),
                    codec: None,
                    directory: Some(directory),
                },
                permissions,
            });
        }
        self.mount_storage(at, resource, permissions, None);
        self.bindings.extend(mappings);
        Ok(())
    }

    pub fn bindings(&self) -> &[BindingSpec] {
        &self.bindings
    }

    pub fn seal(self) -> VfsResult<PreparedFilesystem> {
        Ok(PreparedFilesystem::new(CompiledFilesystem::compile(self)?))
    }
}

#[derive(Clone, Debug)]
pub struct Binding {
    at: VfsPathBuf,
    normalized: Vec<Vec<VfsPathUnit>>,
    kind: BindingKind,
    permissions: Permissions,
}

impl Binding {
    pub fn at(&self) -> &VfsPathBuf {
        &self.at
    }

    pub fn kind(&self) -> &BindingKind {
        &self.kind
    }

    pub const fn permissions(&self) -> Permissions {
        self.permissions
    }

    pub(crate) fn depth(&self) -> usize {
        self.normalized.len()
    }
}

#[derive(Debug)]
pub struct CompiledFilesystem {
    bindings: Vec<Binding>,
}

impl CompiledFilesystem {
    fn compile(plan: FilesystemPlan) -> VfsResult<Self> {
        let mut indexed = BTreeMap::<Vec<Vec<VfsPathUnit>>, Binding>::new();
        let mut storages = HashSet::new();
        for spec in plan.bindings {
            if let BindingKind::Storage {
                resource,
                codec,
                directory: None,
            } = &spec.kind
                && !storages.insert((
                    resource.key(),
                    codec
                        .as_ref()
                        .map(|codec| codec.name.clone())
                        .filter(|_| resource.mounts_per_format()),
                ))
            {
                return Err(VfsError::Unsupported(format!(
                    "storage mounted at {} is already mounted",
                    spec.at.to_string_lossy()
                )));
            }
            let normalized = spec.at.normalized_components();
            let authority = spec.kind.authority();
            if !authority.contains(spec.permissions) {
                return Err(VfsError::AuthorityExceeded {
                    authority,
                    requested: spec.permissions,
                });
            }
            if let Some(existing) = indexed.get(&normalized) {
                return Err(if existing.at == spec.at {
                    VfsError::DuplicateBinding(spec.at)
                } else {
                    VfsError::NameCollision(spec.at)
                });
            }
            indexed.insert(
                normalized.clone(),
                Binding {
                    at: spec.at,
                    normalized,
                    kind: spec.kind,
                    permissions: spec.permissions,
                },
            );
        }

        for (path, binding) in &indexed {
            for depth in 0..path.len() {
                if indexed
                    .get(&path[..depth])
                    .is_some_and(|parent| matches!(parent.kind, BindingKind::File(_)))
                {
                    return Err(VfsError::BindingBelowFile(binding.at.clone()));
                }
            }
        }

        Self::insert_scratch_parents(&mut indexed);
        let mut bindings = indexed.into_values().collect::<Vec<_>>();
        bindings.sort_by(|left, right| {
            left.normalized
                .len()
                .cmp(&right.normalized.len())
                .then_with(|| left.normalized.cmp(&right.normalized))
        });
        Ok(Self { bindings })
    }

    fn insert_scratch_parents(indexed: &mut BTreeMap<Vec<Vec<VfsPathUnit>>, Binding>) {
        let mut missing = BTreeMap::new();
        for binding in indexed.values() {
            let mut parent = binding.at.parent();
            while let Some(at) = parent {
                let normalized = at.normalized_components();
                let covered =
                    (0..=normalized.len()).any(|depth| indexed.contains_key(&normalized[..depth]));
                parent = at.parent();
                if !covered {
                    missing.entry(normalized).or_insert(at);
                }
            }
        }
        let permissions = Permissions::READ | Permissions::WRITE | Permissions::EXECUTE;
        for (normalized, at) in missing {
            indexed.insert(
                normalized.clone(),
                Binding {
                    at,
                    normalized,
                    kind: BindingKind::Tree(Arc::new(Resource::new(
                        Arc::new(TempDirectoryFactory::new()),
                        permissions,
                        ResourceOrigin::Scratch,
                    ))),
                    permissions,
                },
            );
        }
    }

    pub fn bindings(&self) -> &[Binding] {
        &self.bindings
    }

    pub fn resolve(&self, path: &VfsPathBuf) -> Option<&Binding> {
        let normalized = path.normalized_components();
        self.bindings.iter().rev().find(|binding| {
            normalized.starts_with(&binding.normalized)
                && (matches!(
                    binding.kind,
                    BindingKind::Tree(_) | BindingKind::Storage { .. }
                ) || normalized.len() == binding.normalized.len())
        })
    }

    pub(crate) fn exact_binding(&self, path: &VfsPathBuf) -> Option<&Binding> {
        let normalized = path.normalized_components();
        self.bindings
            .iter()
            .find(|binding| binding.normalized == normalized)
    }

    pub fn has_descendant(&self, path: &VfsPathBuf) -> bool {
        let normalized = path.normalized_components();
        self.bindings.iter().any(|binding| {
            binding.normalized.starts_with(&normalized)
                && binding.normalized.len() > normalized.len()
        })
    }

    pub(crate) fn is_mount_point(&self, path: &VfsPathBuf) -> bool {
        self.exact_binding(path).is_some()
    }

    pub(crate) fn mount_children(&self, path: &VfsPathBuf) -> Vec<(VfsComponent, FileKind)> {
        let normalized = path.normalized_components();
        let mut children = BTreeMap::<Vec<VfsPathUnit>, (VfsComponent, FileKind)>::new();
        for binding in &self.bindings {
            if !binding.normalized.starts_with(&normalized)
                || binding.normalized.len() <= normalized.len()
            {
                continue;
            }
            let index = normalized.len();
            let component = binding
                .at
                .as_path()
                .component_iter()
                .nth(index)
                .expect("binding contains descendant component");
            let kind = if binding.normalized.len() == normalized.len() + 1 {
                match binding.kind {
                    BindingKind::Tree(_) | BindingKind::Storage { .. } => FileKind::Directory,
                    BindingKind::File(_) => FileKind::File,
                }
            } else {
                FileKind::Directory
            };
            children.insert(binding.normalized[index].clone(), (component, kind));
        }
        children.into_values().collect()
    }
}
