#![cfg(target_os = "linux")]
use polymer_vfs::{
    FilesystemHost, FilesystemPlan, FinalizationReason, Permissions, Resource, ResourceOrigin,
    TempDirectoryFactory, VfsPathBuf,
};
use polymer_vfs_fuse::FuseFilesystemHost;
use std::{
    fs,
    io::{Read, Seek, SeekFrom, Write},
    sync::Arc,
};

#[test]
fn mounted_files_delegate_mutations_to_the_live_vfs() {
    let host = FuseFilesystemHost;
    assert!(host.supported(), "/dev/fuse is unavailable");
    let native = tempfile::tempdir().unwrap();
    let mut plan = FilesystemPlan::default();
    plan.mount_tree(
        VfsPathBuf::root(),
        Arc::new(Resource::new(
            Arc::new(TempDirectoryFactory::new()),
            Permissions::ALL,
            ResourceOrigin::Scratch,
        )),
        Permissions::ALL,
    );
    plan.mount_tree(
        VfsPathBuf::new("/host").unwrap(),
        Arc::new(Resource::new(
            Arc::new(polymer_vfs::HostDirectoryFactory::new(
                native.path().to_owned(),
                true,
            )),
            Permissions::ALL,
            ResourceOrigin::Scratch,
        )),
        Permissions::ALL,
    );
    let filesystem = Arc::new(plan.seal().unwrap());
    let endpoint = host.allocate_endpoint();
    let root = std::path::PathBuf::from(endpoint.project(VfsPathBuf::root().as_path()));
    let mounted = host.mount(endpoint, filesystem.clone()).unwrap();
    fs::create_dir(root.join("saves")).unwrap();
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(root.join("saves/slot"))
        .unwrap();
    file.write_all(b"first state").unwrap();
    file.sync_all().unwrap();
    fs::rename(root.join("saves/slot"), root.join("saves/renamed")).unwrap();
    file.seek(SeekFrom::Start(6)).unwrap();
    file.write_all(b"save!").unwrap();
    file.seek(SeekFrom::Start(0)).unwrap();
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes, b"first save!");
    drop(file);
    let names = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect::<Vec<_>>();
    assert!(names.iter().any(|name| name == "saves"));
    assert!(names.iter().any(|name| name == "host"));
    let path = VfsPathBuf::new("/saves/renamed").unwrap();
    let handle = filesystem
        .open(
            &path,
            polymer_vfs::OpenOptions {
                read: true,
                ..Default::default()
            },
        )
        .unwrap();
    let mut bytes = [0; 11];
    assert_eq!(handle.read(0, &mut bytes).unwrap(), 11);
    assert_eq!(&bytes, b"first save!");
    drop(handle);
    fs::remove_file(root.join("saves/renamed")).unwrap();
    assert!(fs::read_dir(root.join("saves")).unwrap().next().is_none());
    fs::remove_dir(root.join("saves")).unwrap();
    for executable in [root.join("true"), root.join("host/true")] {
        fs::copy("/usr/bin/true", &executable).unwrap();
        let status = std::process::Command::new(&executable).status().unwrap();
        assert!(
            status.success(),
            "executing {executable:?} failed: {status}"
        );
    }
    mounted.finish(FinalizationReason::ProcessExited).unwrap();
    assert_eq!(
        fs::metadata(&root).unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
}
