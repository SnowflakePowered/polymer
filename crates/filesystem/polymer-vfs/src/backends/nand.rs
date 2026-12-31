use std::sync::Arc;

use polymer_consolestorage::MountableStorage;
use polymer_consolestorage::nand::VirtualNand;
use uuid::Uuid;

use crate::{ExclusiveResourceKey, MaterializationScope, ResourceFactory, VfsResult, Volume};

use super::storage::{StorageFinishFinalizer, StoragePermissions, StorageVolume};

pub struct NandVolumeFactory<N: ?Sized> {
    nand: Arc<N>,
    storage: Arc<dyn MountableStorage>,
    saves: Option<Arc<dyn polymer_consolestorage::SaveRepo>>,
    resource_ids: Vec<Uuid>,
}

impl<N: ?Sized> NandVolumeFactory<N> {
    pub fn new(
        nand: Arc<N>,
        storage: Arc<dyn MountableStorage>,
        saves: Option<Arc<dyn polymer_consolestorage::SaveRepo>>,
        resource_ids: Vec<Uuid>,
    ) -> Self {
        Self {
            nand,
            storage,
            saves,
            resource_ids,
        }
    }
}

impl<N> ResourceFactory<dyn Volume> for NandVolumeFactory<N>
where
    N: VirtualNand + ?Sized + 'static,
{
    fn resource_keys(&self) -> Vec<ExclusiveResourceKey> {
        self.resource_ids
            .iter()
            .copied()
            .map(ExclusiveResourceKey::Resource)
            .collect()
    }

    fn materialize_in(&self, scope: &mut MaterializationScope) -> VfsResult<Arc<dyn Volume>> {
        let storage = self.storage.clone();
        let nand = self.nand.clone();
        let permissions: StoragePermissions = Arc::new(move |path| nand.permissions(path));

        scope.push(Arc::new(StorageFinishFinalizer {
            storage: storage.clone(),
            entry: String::new(),
            after_failed_launch: true,
        }));
        let mut volume = StorageVolume::new(storage, String::new(), permissions);
        volume.saves = self.saves.clone();
        Ok(Arc::new(volume))
    }
}
