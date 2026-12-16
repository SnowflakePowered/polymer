use std::sync::Arc;

use polymer_consolestorage::impls::ps2::Playstation2MemoryCard;
use polymer_consolestorage::{PlatformRepository, StorageKind, VersionedStorage};
use polymer_vfs::{
    FilesystemPlan, MemoryCardStorageFactory, Permissions, PreparedFilesystem, Resource,
    ResourceOrigin, VfsPathBuf, VfsResult, Volume,
};
use uuid::Uuid;

async fn mount(platform: &PlatformRepository, mounts: usize) -> VfsResult<PreparedFilesystem> {
    let id = Uuid::new_v4();
    let card = Playstation2MemoryCard::new_empty(
        VersionedStorage::new(platform.volume(StorageKind::MemoryCard, id)).unwrap(),
        id,
        None,
    )
    .await
    .unwrap();
    let resource: Arc<Resource<dyn Volume>> = Arc::new(Resource::new(
        Arc::new(MemoryCardStorageFactory::new(
            Arc::new(card),
            Vec::new(),
            id,
        )),
        Permissions::ALL,
        ResourceOrigin::Scratch,
    ));
    let mut plan = FilesystemPlan::default();
    for index in 0..mounts {
        plan.mount_storage(
            VfsPathBuf::new(format!("/card{index}")).unwrap(),
            resource.clone(),
            Permissions::ALL,
            None,
        );
    }
    plan.seal()
}

#[tokio::test]
async fn a_storage_can_only_be_mounted_once() {
    let directory = tempfile::tempdir().unwrap();
    let platform = PlatformRepository::open(directory.path().join("platform"), "SONY_PS2").unwrap();
    let filesystem = mount(&platform, 1).await.unwrap();
    assert!(filesystem.materialize().is_ok());
    assert!(mount(&platform, 2).await.is_err());
}
