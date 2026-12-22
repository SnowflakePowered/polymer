use std::sync::Arc;

use polymer_vfs::{
    FileNode, FilesystemPlan, HostDirectoryFactory, HostFileFactory, Permissions, Resource,
    ResourceOrigin, VfsPathBuf, Volume,
};

#[test]
fn renaming_a_mounted_file_moves_its_contents_and_empties_the_mount() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("prefs")).unwrap();
    std::fs::write(root.path().join("settings.xml"), b"<map />").unwrap();
    let directory: Arc<Resource<dyn Volume>> = Arc::new(Resource::new(
        Arc::new(HostDirectoryFactory::new(root.path().join("prefs"), true)),
        Permissions::ALL,
        ResourceOrigin::HostFile,
    ));
    let file: Arc<Resource<dyn FileNode>> = Arc::new(Resource::new(
        Arc::new(HostFileFactory::new(root.path().join("settings.xml"), true)),
        Permissions::ALL,
        ResourceOrigin::HostFile,
    ));
    let mut plan = FilesystemPlan::default();
    plan.mount_tree(
        VfsPathBuf::new("/prefs").unwrap(),
        directory,
        Permissions::ALL,
    );
    plan.mount_file(
        VfsPathBuf::new("/prefs/settings.xml").unwrap(),
        file,
        Permissions::ALL,
    );
    let filesystem = plan.seal().unwrap();
    filesystem.materialize().unwrap();

    filesystem
        .rename_with_options(
            &VfsPathBuf::new("/prefs/settings.xml").unwrap(),
            &VfsPathBuf::new("/prefs/settings.xml.bak").unwrap(),
            false,
        )
        .unwrap();

    assert_eq!(
        std::fs::read(root.path().join("prefs/settings.xml.bak")).unwrap(),
        b"<map />"
    );
    assert!(
        std::fs::read(root.path().join("settings.xml"))
            .unwrap()
            .is_empty()
    );
}
