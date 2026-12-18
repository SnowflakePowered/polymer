use crate::{
    DirectoryEntry, DirectoryIterator, DirectoryNode, FileNode, MaterializationScope, Metadata,
    Node, OpenFile, OpenOptions, ResourceFactory, VfsComponent, VfsError, VfsPathBuf, VfsPathUnit,
    VfsResult, Volume,
};
use asar::{AsarReader, Header};
use memmap2::MmapOptions;
use std::{
    collections::BTreeMap,
    fs::File,
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

type Bytes = Arc<dyn AsRef<[u8]> + Send + Sync>;

enum AsarSource {
    File(PathBuf),
    Memory(Bytes),
}

pub struct AsarVolumeFactory {
    source: AsarSource,
    root: Vec<String>,
}

impl AsarVolumeFactory {
    pub fn new(path: PathBuf) -> Self {
        Self {
            source: AsarSource::File(path),
            root: Vec::new(),
        }
    }

    pub fn memory(bytes: Arc<[u8]>, root: &str) -> Self {
        Self {
            source: AsarSource::Memory(Arc::new(bytes)),
            root: root
                .split('/')
                .filter(|part| !part.is_empty())
                .map(str::to_owned)
                .collect(),
        }
    }
}

impl ResourceFactory<dyn Volume> for AsarVolumeFactory {
    fn materialize_in(&self, _scope: &mut MaterializationScope) -> VfsResult<Arc<dyn Volume>> {
        let mapping: Bytes = match &self.source {
            AsarSource::File(path) => {
                let file = File::open(path)?;
                Arc::new(unsafe { MmapOptions::new().map(&file)? })
            }
            AsarSource::Memory(bytes) => bytes.clone(),
        };
        let data = (*mapping).as_ref();
        let (header, offset) = Header::read(&mut &data[..])?;
        validate_header(&header)?;
        let reader = AsarReader::new_from_header(header, offset, data, None)?;
        Ok(Arc::new(
            AsarVolume::from_reader(mapping.clone(), &reader)?.at(&self.root)?,
        ))
    }
}

fn validate_header(header: &Header) -> VfsResult<()> {
    match header {
        Header::File(file) if file.unpacked() => {
            Err(VfsError::Asar("unpacked entries are not supported".into()))
        }
        Header::File(_) => Ok(()),
        Header::Link { .. } => Err(VfsError::Asar("symbolic links are not supported".into())),
        Header::Directory { files } => {
            for (name, child) in files {
                VfsComponent::new(name)?;
                validate_header(child)?;
            }
            Ok(())
        }
    }
}

struct AsarVolume {
    inner: Arc<AsarInner>,
    root: usize,
}

struct AsarInner {
    mapping: Bytes,
    nodes: Vec<AsarNode>,
}

type ChildrenMap = BTreeMap<Vec<VfsPathUnit>, (VfsComponent, usize)>;

enum AsarNode {
    Directory(ChildrenMap),
    File { range: Range<usize> },
}

struct AsarDirectory {
    archive: Arc<AsarInner>,
    node: usize,
}

#[derive(Clone)]
struct AsarFile {
    mapping: Bytes,
    range: Range<usize>,
}

impl AsarVolume {
    const ROOT: usize = 0;

    fn from_reader(mapping: Bytes, reader: &AsarReader<'_>) -> VfsResult<Self> {
        let mut builder = AsarBuilder {
            nodes: vec![AsarNode::Directory(BTreeMap::new())],
            paths: BTreeMap::from([(Vec::new(), Self::ROOT)]),
        };

        let mut directories = reader.directories().keys().collect::<Vec<_>>();
        directories.sort_by_key(|path| path.components().count());
        for path in directories {
            builder.ensure_components(&archive_components(path)?)?;
        }

        for (path, file) in reader.files() {
            let components = archive_components(path)?;
            let (name, parent_components) = components
                .split_last()
                .ok_or_else(|| VfsError::Asar("archive file has no name".into()))?;
            let (parent, mut path_key) = builder.ensure_components(parent_components)?;
            let normalized = name.normalized();
            path_key.push(normalized.clone());
            if builder.paths.contains_key(&path_key) {
                return Err(VfsError::NameCollision(archive_vfs_path(path)?));
            }
            let node = builder.allocate(AsarNode::File {
                range: data_range((*mapping).as_ref(), file.data())?,
            });
            builder.paths.insert(path_key, node);
            let AsarNode::Directory(children) = builder.nodes.get_mut(parent).unwrap() else {
                unreachable!()
            };
            children.insert(normalized, (name.clone(), node));
        }

        Ok(Self {
            inner: Arc::new(AsarInner {
                mapping,
                nodes: builder.nodes,
            }),
            root: Self::ROOT,
        })
    }

    fn at(mut self, path: &[String]) -> VfsResult<Self> {
        for name in path {
            let AsarNode::Directory(children) =
                self.inner.nodes.get(self.root).ok_or(VfsError::StaleNode)?
            else {
                return Err(VfsError::NotDirectory(VfsPathBuf::root()));
            };
            self.root = children
                .get(&VfsComponent::new(name)?.normalized())
                .map(|(_, child)| *child)
                .ok_or_else(|| {
                    VfsError::Asar(format!("archive has no directory '{}'", path.join("/")))
                })?;
        }
        Ok(self)
    }
}

struct AsarBuilder {
    nodes: Vec<AsarNode>,
    paths: BTreeMap<Vec<Vec<VfsPathUnit>>, usize>,
}

impl AsarBuilder {
    fn allocate(&mut self, value: AsarNode) -> usize {
        self.nodes.push(value);
        self.nodes.len() - 1
    }

    fn ensure_components(
        &mut self,
        components: &[VfsComponent],
    ) -> VfsResult<(usize, Vec<Vec<VfsPathUnit>>)> {
        let mut current = AsarVolume::ROOT;
        let mut path = Vec::new();
        for name in components {
            let normalized = name.normalized();
            path.push(normalized.clone());
            if let Some(node) = self.paths.get(&path) {
                if !matches!(self.nodes.get(*node), Some(AsarNode::Directory(_))) {
                    return Err(VfsError::NameCollision(VfsPathBuf::root()));
                }
                current = *node;
                continue;
            }
            let node = self.allocate(AsarNode::Directory(BTreeMap::new()));
            self.paths.insert(path.clone(), node);
            let AsarNode::Directory(children) = self.nodes.get_mut(current).unwrap() else {
                unreachable!()
            };
            if children.insert(normalized, (name.clone(), node)).is_some() {
                return Err(VfsError::NameCollision(VfsPathBuf::root()));
            }
            current = node;
        }
        Ok((current, path))
    }
}

impl AsarInner {
    fn node(self: &Arc<Self>, node: usize) -> VfsResult<Node> {
        match self.nodes.get(node).ok_or(VfsError::StaleNode)? {
            AsarNode::Directory(_) => Ok(Node::Directory(Arc::new(AsarDirectory {
                archive: self.clone(),
                node,
            }))),
            AsarNode::File { range } => Ok(Node::File(Arc::new(AsarFile {
                mapping: self.mapping.clone(),
                range: range.clone(),
            }))),
        }
    }
}

impl Volume for AsarVolume {
    fn root(&self) -> VfsResult<Arc<dyn DirectoryNode>> {
        Ok(Arc::new(AsarDirectory {
            archive: self.inner.clone(),
            node: self.root,
        }))
    }
}

impl AsarDirectory {
    fn children(&self) -> VfsResult<&ChildrenMap> {
        match self
            .archive
            .nodes
            .get(self.node)
            .ok_or(VfsError::StaleNode)?
        {
            AsarNode::Directory(children) => Ok(children),
            AsarNode::File { .. } => Err(VfsError::NotDirectory(VfsPathBuf::root())),
        }
    }
}

impl DirectoryNode for AsarDirectory {
    fn metadata(&self) -> VfsResult<Metadata> {
        Ok(Metadata::directory(true))
    }

    fn lookup(&self, name: &VfsComponent) -> VfsResult<Option<Node>> {
        self.children()?
            .get(&name.normalized())
            .map(|(_, child)| self.archive.node(*child))
            .transpose()
    }

    fn read_dir(&self) -> VfsResult<Box<DirectoryIterator>> {
        let entries = self
            .children()?
            .values()
            .map(|(name, child)| {
                Ok(DirectoryEntry {
                    name: name.clone(),
                    metadata: self.archive.node(*child)?.metadata()?,
                })
            })
            .collect::<Vec<_>>();
        Ok(Box::new(entries.into_iter()))
    }
}

impl FileNode for AsarFile {
    fn metadata(&self) -> VfsResult<Metadata> {
        Ok(Metadata::file(self.range.len() as u64, true))
    }

    fn open(&self, options: OpenOptions) -> VfsResult<Box<dyn OpenFile>> {
        if options.write || options.truncate {
            return Err(VfsError::PermissionDenied(VfsPathBuf::root()));
        }
        Ok(Box::new(self.clone()))
    }
}

impl OpenFile for AsarFile {
    fn metadata(&self) -> VfsResult<Metadata> {
        Ok(Metadata::file(self.range.len() as u64, true))
    }

    fn read(&self, offset: u64, buffer: &mut [u8]) -> VfsResult<usize> {
        let offset = usize::try_from(offset)
            .map_err(|_| VfsError::Unsupported("file offset exceeds host address space".into()))?;
        if offset >= self.range.len() {
            return Ok(0);
        }
        let count = buffer.len().min(self.range.len() - offset);
        let start = self.range.start + offset;
        buffer[..count].copy_from_slice(&(*self.mapping).as_ref()[start..start + count]);
        Ok(count)
    }

    fn flush(&self) -> VfsResult<()> {
        Ok(())
    }

    fn sync(&self) -> VfsResult<()> {
        Ok(())
    }
}

fn data_range(mapping: &[u8], data: &[u8]) -> VfsResult<Range<usize>> {
    if data.is_empty() {
        return Ok(0..0);
    }
    let base = mapping.as_ptr() as usize;
    let start = (data.as_ptr() as usize)
        .checked_sub(base)
        .ok_or_else(|| VfsError::Asar("file data is outside archive mapping".into()))?;
    let end = start
        .checked_add(data.len())
        .ok_or_else(|| VfsError::Asar("file range overflows address space".into()))?;
    if end > mapping.len() {
        return Err(VfsError::Asar(
            "file data is outside archive mapping".into(),
        ));
    }
    Ok(start..end)
}

fn archive_components(path: &Path) -> VfsResult<Vec<VfsComponent>> {
    path.iter()
        .map(|name| {
            name.to_str()
                .ok_or_else(|| VfsError::Asar("archive path is not Unicode".into()))
                .and_then(VfsComponent::new)
        })
        .collect()
}

fn archive_vfs_path(path: &Path) -> VfsResult<VfsPathBuf> {
    let mut value = String::from("/");
    value.push_str(
        path.to_str()
            .ok_or_else(|| VfsError::Asar("archive path is not Unicode".into()))?
            .replace('\\', "/")
            .as_str(),
    );
    VfsPathBuf::new(value)
}
