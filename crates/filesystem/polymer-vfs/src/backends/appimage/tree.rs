use super::{Image, ImageEntry, ImageEntryKind};
use crate::{
    DirectoryEntry, DirectoryIterator, DirectoryNode, FileNode, Metadata, Node, OpenFile,
    OpenOptions, VfsComponent, VfsError, VfsPathBuf, VfsPathUnit, VfsResult, Volume,
};
use std::{collections::BTreeMap, sync::Arc};

type Children = BTreeMap<Vec<VfsPathUnit>, (VfsComponent, usize)>;

enum TreeNode {
    Directory(Children),
    File { id: u64, len: u64 },
}

/// The image's hierarchy. The VFS has no symbolic links, so each link inside
/// the image becomes another name for its target.
pub(super) struct ImageVolume {
    image: Arc<dyn Image>,
    nodes: Arc<Vec<TreeNode>>,
}

impl ImageVolume {
    const ROOT: usize = 0;
    const LINK_PASSES: usize = 8;

    pub(super) fn new(image: Box<dyn Image>) -> VfsResult<Self> {
        let mut nodes = vec![TreeNode::Directory(Children::new())];
        let mut links = Vec::new();
        for ImageEntry { path, kind } in image.entries()? {
            match kind {
                ImageEntryKind::Directory => {
                    Self::directory(&mut nodes, &path);
                }
                ImageEntryKind::File { id, len } => {
                    Self::insert(&mut nodes, &path, TreeNode::File { id, len });
                }
                ImageEntryKind::Symlink(target) => links.push((path, target)),
            }
        }
        for _ in 0..Self::LINK_PASSES {
            let pending = links.len();
            links.retain(|(path, target)| !Self::link(&mut nodes, path, target));
            if links.len() == pending {
                break;
            }
        }
        for (path, target) in &links {
            tracing::debug!(path = path.join("/"), %target, "skipping a link that leaves the AppImage");
        }
        Ok(Self {
            image: Arc::from(image),
            nodes: Arc::new(nodes),
        })
    }

    fn children(nodes: &mut [TreeNode], node: usize) -> Option<&mut Children> {
        match nodes.get_mut(node) {
            Some(TreeNode::Directory(children)) => Some(children),
            _ => None,
        }
    }

    fn directory(nodes: &mut Vec<TreeNode>, path: &[String]) -> Option<usize> {
        let mut current = Self::ROOT;
        for name in path {
            let name = VfsComponent::new(name).ok()?;
            let existing = Self::children(nodes, current)?
                .get(&name.normalized())
                .map(|(_, child)| *child);
            current = match existing {
                Some(child) => child,
                None => {
                    nodes.push(TreeNode::Directory(Children::new()));
                    let child = nodes.len() - 1;
                    Self::children(nodes, current)?.insert(name.normalized(), (name, child));
                    child
                }
            };
        }
        Self::children(nodes, current).map(|_| current)
    }

    fn attach(nodes: &mut Vec<TreeNode>, path: &[String], node: usize) -> bool {
        let Some((name, parent)) = path.split_last() else {
            return false;
        };
        let (Some(parent), Ok(name)) = (Self::directory(nodes, parent), VfsComponent::new(name))
        else {
            return false;
        };
        Self::children(nodes, parent)
            .expect("directory returns directories")
            .entry(name.normalized())
            .or_insert((name, node));
        true
    }

    fn insert(nodes: &mut Vec<TreeNode>, path: &[String], node: TreeNode) {
        nodes.push(node);
        let index = nodes.len() - 1;
        if !Self::attach(nodes, path, index) {
            nodes.pop();
        }
    }

    fn lookup(nodes: &[TreeNode], path: &[String]) -> Option<usize> {
        path.iter().try_fold(Self::ROOT, |current, name| {
            let TreeNode::Directory(children) = nodes.get(current)? else {
                return None;
            };
            let name = VfsComponent::new(name).ok()?;
            children.get(&name.normalized()).map(|(_, child)| *child)
        })
    }

    /// Resolves a relative link against its directory. Links that leave the
    /// image, point at an ancestor, or name a link not resolved yet stay.
    fn link(nodes: &mut Vec<TreeNode>, path: &[String], target: &str) -> bool {
        if target.starts_with('/') {
            return false;
        }
        let mut resolved = path[..path.len() - 1].to_vec();
        for component in target.split('/') {
            match component {
                "" | "." => {}
                ".." => {
                    if resolved.pop().is_none() {
                        return false;
                    }
                }
                name => resolved.push(name.to_owned()),
            }
        }
        if path.starts_with(&resolved) {
            return false;
        }
        Self::lookup(nodes, &resolved).is_some_and(|node| Self::attach(nodes, path, node))
    }

    fn node(&self, node: usize) -> VfsResult<Node> {
        match self.nodes.get(node).ok_or(VfsError::StaleNode)? {
            TreeNode::Directory(_) => Ok(Node::Directory(Arc::new(ImageDirectory {
                volume: self.share(),
                node,
            }))),
            TreeNode::File { id, len } => Ok(Node::File(Arc::new(ImageFile {
                image: self.image.clone(),
                id: *id,
                len: *len,
            }))),
        }
    }

    fn share(&self) -> Self {
        Self {
            image: self.image.clone(),
            nodes: self.nodes.clone(),
        }
    }
}

impl Volume for ImageVolume {
    fn root(&self) -> VfsResult<Arc<dyn DirectoryNode>> {
        Ok(Arc::new(ImageDirectory {
            volume: self.share(),
            node: Self::ROOT,
        }))
    }
}

struct ImageDirectory {
    volume: ImageVolume,
    node: usize,
}

impl ImageDirectory {
    fn children(&self) -> VfsResult<&Children> {
        match self.volume.nodes.get(self.node) {
            Some(TreeNode::Directory(children)) => Ok(children),
            _ => Err(VfsError::StaleNode),
        }
    }
}

impl DirectoryNode for ImageDirectory {
    fn metadata(&self) -> VfsResult<Metadata> {
        Ok(Metadata::directory(true))
    }

    fn lookup(&self, name: &VfsComponent) -> VfsResult<Option<Node>> {
        self.children()?
            .get(&name.normalized())
            .map(|(_, child)| self.volume.node(*child))
            .transpose()
    }

    fn read_dir(&self) -> VfsResult<Box<DirectoryIterator>> {
        let entries = self
            .children()?
            .values()
            .map(|(name, child)| {
                Ok(DirectoryEntry {
                    name: name.clone(),
                    metadata: self.volume.node(*child)?.metadata()?,
                })
            })
            .collect::<Vec<_>>();
        Ok(Box::new(entries.into_iter()))
    }
}

#[derive(Clone)]
struct ImageFile {
    image: Arc<dyn Image>,
    id: u64,
    len: u64,
}

impl FileNode for ImageFile {
    fn metadata(&self) -> VfsResult<Metadata> {
        Ok(Metadata::file(self.len, true))
    }

    fn open(&self, options: OpenOptions) -> VfsResult<Box<dyn OpenFile>> {
        if options.write || options.truncate {
            return Err(VfsError::PermissionDenied(VfsPathBuf::root()));
        }
        Ok(Box::new(self.clone()))
    }
}

impl OpenFile for ImageFile {
    fn metadata(&self) -> VfsResult<Metadata> {
        Ok(Metadata::file(self.len, true))
    }

    fn read(&self, offset: u64, buffer: &mut [u8]) -> VfsResult<usize> {
        if offset >= self.len {
            return Ok(0);
        }
        let count = buffer
            .len()
            .min(usize::try_from(self.len - offset).unwrap_or(usize::MAX));
        self.image.read(self.id, offset, &mut buffer[..count])
    }

    fn flush(&self) -> VfsResult<()> {
        Ok(())
    }

    fn sync(&self) -> VfsResult<()> {
        Ok(())
    }
}
