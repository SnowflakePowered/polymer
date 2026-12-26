use std::sync::Arc;

use polymer_vfs::{
    FilesystemPlan, HostDirectoryFactory, Permissions, Resource, ResourceOrigin, VfsPathBuf, Volume,
};

#[test]
fn directories_created_beside_a_nested_mount_keep_their_whole_path() {
    let root = tempfile::tempdir().unwrap();
    let mount = |name: &str| -> Arc<Resource<dyn Volume>> {
        let path = root.path().join(name);
        std::fs::create_dir(&path).unwrap();
        Arc::new(Resource::new(
            Arc::new(HostDirectoryFactory::new(path, true)),
            Permissions::ALL,
            ResourceOrigin::HostFile,
        ))
    };
    let mut plan = FilesystemPlan::default();
    plan.mount_tree(
        VfsPathBuf::new("/android").unwrap(),
        mount("scratch"),
        Permissions::ALL,
    );
    plan.mount_tree(
        VfsPathBuf::new("/android/external/files/vita").unwrap(),
        mount("nand"),
        Permissions::ALL,
    );
    let filesystem = plan.seal().unwrap();
    filesystem.materialize().unwrap();

    for name in ["shaderlog", "texturelog"] {
        let path = VfsPathBuf::new(&format!("/android/external/files/{name}")).unwrap();
        filesystem.create_dir(&path).unwrap();
        assert!(filesystem.metadata(&path).is_ok());
        assert!(
            root.path()
                .join("scratch/external/files")
                .join(name)
                .is_dir()
        );
    }
}
