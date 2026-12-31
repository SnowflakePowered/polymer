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

#[test]
fn directory_codec_routes_new_directories_and_renames_to_the_backing_tree() {
    let root = tempfile::tempdir().unwrap();
    let resource: Arc<Resource<dyn Volume>> = Arc::new(Resource::new(
        Arc::new(polymer_vfs::HostDirectoryFactory::new(
            root.path().to_owned(),
            true,
        )),
        Permissions::ALL,
        ResourceOrigin::HostFile,
    ));
    let mut plan = FilesystemPlan::default();
    plan.mount_storage(
        VfsPathBuf::new("/nand").unwrap(),
        resource,
        Permissions::ALL,
        Some(polymer_vfs::StorageCodec::Directories(
            polymer_consolestorage::DirectoryCodec {
                context: Default::default(),
                build: Arc::new(|_| {
                    Ok([(
                        "user/save/guest/account/game".into(),
                        "user/save/0000000000000001/0".into(),
                    )]
                    .into())
                }),
            },
        )),
    );
    let fs = plan.seal().unwrap();
    fs.materialize().unwrap();
    let path =
        |name| VfsPathBuf::new(format!("/nand/user/save/guest/account/game/{name}")).unwrap();
    fs.create_dir(&path("pending")).unwrap();
    fs.rename(&path("pending"), &path("committed")).unwrap();
    assert!(
        root.path()
            .join("user/save/0000000000000001/0/committed")
            .is_dir()
    );
    let listing = fs
        .read_dir(&VfsPathBuf::new("/nand/user/save/guest/account").unwrap())
        .unwrap();
    assert_eq!(listing[0].name.to_string_lossy(), "game");
}
