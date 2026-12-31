use std::sync::Arc;

use parking_lot::Mutex;
use polymer_consolestorage::{BatterySaveRepo, BatterySaveView};
use uuid::Uuid;

use crate::{
    DirectoryNode, ExclusiveResourceKey, FinalizationReason, MaterializationScope, Node,
    ResourceFactory, ResourceLease, VfsError, VfsPath, VfsResult, Volume,
};

use super::storage::{StorageFileNode, unrestricted};

pub struct BatteryStorageFactory {
    repository: Arc<BatterySaveRepo>,
    resource_id: Uuid,
}

impl BatteryStorageFactory {
    pub fn new(repository: Arc<BatterySaveRepo>, resource_id: Uuid) -> Self {
        Self {
            repository,
            resource_id,
        }
    }
}

impl ResourceFactory<dyn Volume> for BatteryStorageFactory {
    fn resource_keys(&self) -> Vec<ExclusiveResourceKey> {
        vec![ExclusiveResourceKey::Resource(self.resource_id)]
    }

    fn mounts_per_format(&self) -> bool {
        true
    }

    fn materialize_in(&self, scope: &mut MaterializationScope) -> VfsResult<Arc<dyn Volume>> {
        let volume = Arc::new(BatteryStorageVolume {
            repository: self.repository.clone(),
            views: Mutex::new(Vec::new()),
        });
        scope.push(volume.clone());
        Ok(volume)
    }
}

struct BatteryStorageVolume {
    repository: Arc<BatterySaveRepo>,
    views: Mutex<Vec<BatterySaveView>>,
}

impl Volume for BatteryStorageVolume {
    fn root(&self) -> VfsResult<Arc<dyn DirectoryNode>> {
        Err(VfsError::Unsupported(
            "battery storage is a single file".to_owned(),
        ))
    }

    fn mount(&self, codec: Option<crate::StorageCodec>) -> VfsResult<crate::StorageMount> {
        let view = self
            .repository
            .view(codec.map(crate::StorageCodec::folder).transpose()?)?;
        let node = Node::File(Arc::new(StorageFileNode::new(
            view.storage().clone(),
            view.entry().to_owned(),
            unrestricted(),
        )));
        self.views.lock().push(view);
        Ok(crate::StorageMount::Node(node))
    }

    fn rename(&self, _source: &VfsPath, _target: &VfsPath) -> VfsResult<()> {
        Err(VfsError::Unsupported(
            "a battery storage root cannot be renamed".to_owned(),
        ))
    }
}

impl ResourceLease for BatteryStorageVolume {
    fn finalize(&self, reason: FinalizationReason) -> VfsResult<()> {
        if reason == FinalizationReason::LaunchFailed {
            return Ok(());
        }
        let views = self.views.lock().clone();
        for view in views {
            view.storage().finish(view.entry())?;
        }
        Ok(())
    }
}
