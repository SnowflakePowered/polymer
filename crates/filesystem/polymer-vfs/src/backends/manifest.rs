use crate::{
    DirectoryEntry, DirectoryIterator, DirectoryNode, MaterializationScope, Metadata, Node,
    PackageDirectoryFactory, ResourceFactory, VfsComponent, VfsPathBuf, VfsResult, Volume,
    path::NormalizedPath,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::Arc,
};

pub struct ManifestVolume {
    root: Arc<tempfile::TempDir>,
    patch: Option<(VfsComponent, Arc<Entry>)>,
}

struct Entry {
    name: VfsComponent,
    node: Node,
}

impl Entry {
    fn at(path: &str, node: Node) -> VfsResult<Arc<Self>> {
        let mut parts = path.rsplit('/');
        let mut entry = Arc::new(Self {
            name: VfsComponent::new(parts.next().unwrap())?,
            node,
        });
        for part in parts {
            entry = Arc::new(Self {
                name: VfsComponent::new(part)?,
                node: Node::Directory(entry),
            });
        }
        Ok(entry)
    }
}

impl DirectoryNode for Entry {
    fn metadata(&self) -> VfsResult<Metadata> {
        Ok(Metadata::directory(true))
    }

    fn lookup(&self, name: &VfsComponent) -> VfsResult<Option<Node>> {
        Ok((name.normalized() == self.name.normalized()).then(|| self.node.clone()))
    }

    fn read_dir(&self) -> VfsResult<Box<DirectoryIterator>> {
        Ok(Box::new(std::iter::once(Ok(DirectoryEntry {
            name: self.name.clone(),
            metadata: self.node.metadata()?,
        }))))
    }
}

impl ManifestVolume {
    pub fn new(root: Arc<tempfile::TempDir>) -> Self {
        Self { root, patch: None }
    }

    pub fn patched(
        root: Arc<tempfile::TempDir>,
        source: &str,
        target: &str,
        overlay: polymer_patch::PatchOverlay,
    ) -> VfsResult<Self> {
        let source = VfsComponent::new(source)?;
        let file = super::PatchedFileFactory(Arc::new(overlay));
        let entry = Entry::at(target, Node::File(Arc::new(file)))?;
        Ok(Self {
            root,
            patch: Some((source, entry)),
        })
    }
}

impl ResourceFactory<dyn Volume> for ManifestVolume {
    fn materialize_in(&self, scope: &mut MaterializationScope) -> VfsResult<Arc<dyn Volume>> {
        let tree =
            PackageDirectoryFactory::new(self.root.path().to_owned()).materialize_in(scope)?;
        let mut root = tree.root()?;
        if let Some((source, entry)) = &self.patch {
            root = Arc::new(Union {
                layers: vec![root, entry.clone()],
                path: Vec::new(),
                hidden: Arc::new([vec![source.normalized()]].into()),
            });
        }
        Ok(Arc::new(ManifestRoot {
            _lease: self.root.clone(),
            root,
        }))
    }
}

struct ManifestRoot {
    _lease: Arc<tempfile::TempDir>,
    root: Arc<dyn DirectoryNode>,
}
impl Volume for ManifestRoot {
    fn root(&self) -> VfsResult<Arc<dyn DirectoryNode>> {
        Ok(self.root.clone())
    }
}

pub struct OverlayFactory {
    pub base: PathBuf,
    pub upper: Arc<tempfile::TempDir>,
    pub prefix: String,
    pub hidden: BTreeSet<String>,
}

impl ResourceFactory<dyn Volume> for OverlayFactory {
    fn materialize_in(&self, scope: &mut MaterializationScope) -> VfsResult<Arc<dyn Volume>> {
        let base = PackageDirectoryFactory::new(self.base.clone()).materialize_in(scope)?;
        let upper =
            PackageDirectoryFactory::new(self.upper.path().to_owned()).materialize_in(scope)?;
        let mut layer = upper.root()?;
        let mut prefix = Vec::new();
        if !self.prefix.is_empty() {
            layer = Entry::at(&self.prefix, Node::Directory(layer))?;
            prefix = VfsPathBuf::new(format!("/{}", self.prefix))?.normalized_components();
        }
        let mut hidden = BTreeSet::new();
        for name in &self.hidden {
            let mut path = prefix.clone();
            path.extend(VfsPathBuf::new(format!("/{name}"))?.normalized_components());
            hidden.insert(path);
        }
        Ok(Arc::new(ManifestRoot {
            _lease: self.upper.clone(),
            root: Arc::new(Union {
                layers: vec![base.root()?, layer],
                path: Vec::new(),
                hidden: Arc::new(hidden),
            }),
        }))
    }
}

struct Union {
    layers: Vec<Arc<dyn DirectoryNode>>,
    path: NormalizedPath,
    hidden: Arc<BTreeSet<NormalizedPath>>,
}

impl DirectoryNode for Union {
    fn metadata(&self) -> VfsResult<Metadata> {
        Ok(Metadata::directory(true))
    }

    fn lookup(&self, name: &VfsComponent) -> VfsResult<Option<Node>> {
        let mut path = self.path.clone();
        path.push(name.normalized());
        if self.hidden.contains(&path) {
            return Ok(None);
        }

        let mut layers = Vec::new();
        for layer in self.layers.iter().rev() {
            match layer.lookup(name)? {
                Some(Node::Directory(dir)) => layers.push(dir),
                Some(node) if layers.is_empty() => return Ok(Some(node)),
                Some(_) => break,
                None => {}
            }
        }
        if layers.is_empty() {
            return Ok(None);
        }
        if layers.len() == 1
            && !self
                .hidden
                .range::<NormalizedPath, _>(&path..)
                .next()
                .is_some_and(|p| p.starts_with(&path))
        {
            return Ok(layers.pop().map(Node::Directory));
        }
        layers.reverse();
        Ok(Some(Node::Directory(Arc::new(Self {
            layers,
            path,
            hidden: self.hidden.clone(),
        }))))
    }

    fn read_dir(&self) -> VfsResult<Box<DirectoryIterator>> {
        let mut entries = BTreeMap::new();
        let mut path = self.path.clone();
        for layer in &self.layers {
            for item in layer.read_dir()? {
                let entry = item?;
                path.push(entry.name.normalized());
                let hidden = self.hidden.contains(&path);
                let key = path.pop().unwrap();
                if !hidden {
                    entries.insert(key, entry);
                }
            }
        }
        Ok(Box::new(entries.into_values().map(Ok)))
    }
}
