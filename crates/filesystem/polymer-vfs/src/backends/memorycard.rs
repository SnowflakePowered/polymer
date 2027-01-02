use std::sync::Arc;

use parking_lot::Mutex;
use polymer_consolestorage::savegame::SaveDepotId;
use polymer_consolestorage::{EntryKind, MemoryCard, MemoryCardView, PreparedCard};
use uuid::Uuid;

use crate::{
    ExclusiveResourceKey, FileNode, FinalizationReason, MaterializationScope, Native, Node,
    ResourceFactory, ResourceLease, VfsError, VfsPath, VfsPathBuf, VfsResult, Volume,
};

use super::storage::{StorageFileNode, StorageFinishFinalizer, StorageVolume, unrestricted};

pub struct MemoryCardFileFactory {
    view: MemoryCardView,
    resource_id: Uuid,
}

impl MemoryCardFileFactory {
    pub fn new(view: MemoryCardView, resource_id: Uuid) -> VfsResult<Self> {
        if view.kind() != EntryKind::File {
            return Err(VfsError::IsDirectory(VfsPathBuf::storage(view.entry())));
        }
        Ok(Self { view, resource_id })
    }
}

impl ResourceFactory<dyn FileNode> for MemoryCardFileFactory {
    fn resource_keys(&self) -> Vec<ExclusiveResourceKey> {
        vec![ExclusiveResourceKey::Resource(self.resource_id)]
    }

    fn materialize_in(&self, scope: &mut MaterializationScope) -> VfsResult<Arc<dyn FileNode>> {
        scope.push(Arc::new(StorageFinishFinalizer {
            storage: self.view.storage().clone(),
            entry: self.view.entry().to_owned(),
            after_failed_launch: false,
        }));
        Ok(Arc::new(StorageFileNode::new(
            self.view.storage().clone(),
            self.view.entry().to_owned(),
            unrestricted(),
        )))
    }
}

pub struct MemoryCardStorageFactory {
    card: PreparedCard,
    resource_id: Uuid,
}

impl MemoryCardStorageFactory {
    pub fn new(card: Arc<dyn MemoryCard>, primary: Vec<SaveDepotId>, resource_id: Uuid) -> Self {
        Self::prepared(PreparedCard::Saves { card, primary }, resource_id)
    }

    pub fn prepared(card: PreparedCard, resource_id: Uuid) -> Self {
        Self { card, resource_id }
    }
}

impl ResourceFactory<dyn Volume> for MemoryCardStorageFactory {
    fn resource_keys(&self) -> Vec<ExclusiveResourceKey> {
        vec![ExclusiveResourceKey::Resource(self.resource_id)]
    }

    fn materialize_in(&self, scope: &mut MaterializationScope) -> VfsResult<Arc<dyn Volume>> {
        match &self.card {
            PreparedCard::Saves { card, primary } => {
                let volume = Arc::new(MemoryCardStorageVolume {
                    card: card.clone(),
                    primary: primary.clone(),
                    view: Mutex::new(None),
                });
                scope.push(volume.clone());
                Ok(volume)
            }
            PreparedCard::Filesystem(session) => {
                let volume = Arc::new(super::sdcard::CardVolume::new(session.clone()));
                scope.push(volume.clone());
                Ok(volume)
            }
        }
    }
}

struct MemoryCardStorageVolume {
    card: Arc<dyn MemoryCard>,
    primary: Vec<SaveDepotId>,
    view: Mutex<Option<MountedMemoryCardView>>,
}

struct MountedMemoryCardView {
    format: String,
    view: MemoryCardView,
    volume: Option<Arc<dyn Volume>>,
}

impl Volume for MemoryCardStorageVolume {
    fn root(&self) -> VfsResult<Arc<dyn crate::DirectoryNode>> {
        Err(VfsError::Unsupported(
            "memory-card storage has no directory root".into(),
        ))
    }

    fn mount(&self, codec: Option<crate::StorageCodec>) -> VfsResult<crate::StorageMount> {
        let format = codec
            .as_ref()
            .map_or_else(|| "raw".to_owned(), |codec| codec.name().to_owned());
        let view = self.card.view(
            &self.primary,
            codec.map(crate::StorageCodec::folder).transpose()?,
        )?;
        self.attach(format, view).map(crate::StorageMount::Node)
    }

    fn rename(&self, source: &VfsPath, target: &VfsPath) -> VfsResult<()> {
        self.route_pair(source, target, |volume, src, dst| volume.rename(src, dst))
    }

    fn replace(&self, source: &VfsPath, target: &VfsPath) -> VfsResult<()> {
        self.route_pair(source, target, |volume, src, dst| volume.replace(src, dst))
    }

    fn detach(&self, source: &VfsPath) -> VfsResult<()> {
        let (volume, source) = self.route(source)?;
        volume.detach(source.as_path())
    }
}

impl MemoryCardStorageVolume {
    fn attach(&self, format: String, view: MemoryCardView) -> VfsResult<Node> {
        let (node, volume) = match view.kind() {
            EntryKind::File => (
                Node::File(Arc::new(StorageFileNode::new(
                    view.storage().clone(),
                    view.entry().to_owned(),
                    unrestricted(),
                ))),
                None,
            ),
            EntryKind::Directory => {
                let volume: Arc<dyn Volume> = Arc::new(StorageVolume::new(
                    view.storage().clone(),
                    view.entry().to_owned(),
                    unrestricted(),
                ));
                (Node::Directory(volume.root()?), Some(volume))
            }
        };
        *self.view.lock() = Some(MountedMemoryCardView {
            format,
            view,
            volume,
        });
        Ok(node)
    }

    fn route_pair(
        &self,
        source: &VfsPath,
        target: &VfsPath,
        op: impl FnOnce(&dyn Volume, &VfsPath, &VfsPath) -> VfsResult<()>,
    ) -> VfsResult<()> {
        let (volume, source) = self.route(source)?;
        let (_, target) = self.route(target)?;
        op(&*volume, source.as_path(), target.as_path())
    }

    fn route(&self, path: &VfsPath) -> VfsResult<(Arc<dyn Volume>, VfsPathBuf)> {
        let mut components = path.component_iter();
        let format = components.next().ok_or_else(|| {
            VfsError::Unsupported("a memory-card storage root cannot be mutated".into())
        })?;
        let format = Native::units_to_string_lossy(format.as_slice());
        let volume = self
            .view
            .lock()
            .as_ref()
            .filter(|mounted| mounted.format == format)
            .and_then(|mounted| mounted.volume.clone())
            .ok_or_else(|| VfsError::NotDirectory(path.to_owned()))?;
        let mut relative = VfsPathBuf::root();
        for component in components {
            relative = relative.as_path().join(&component);
        }
        Ok((volume, relative))
    }
}

impl ResourceLease for MemoryCardStorageVolume {
    fn finalize(&self, reason: FinalizationReason) -> VfsResult<()> {
        if reason == FinalizationReason::LaunchFailed {
            return Ok(());
        }
        let view = self
            .view
            .lock()
            .as_ref()
            .map(|mounted| mounted.view.clone());
        match view {
            Some(view) => Ok(view.storage().finish(view.entry())?),
            None => Ok(()),
        }
    }
}
