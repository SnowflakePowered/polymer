#![cfg(unix)]

use polymer_vfs::ExclusiveResourceKey;

#[test]
fn backslashes_in_unix_file_names_do_not_alias_nested_paths() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("x")).unwrap();
    std::fs::write(root.path().join("x").join("y"), b"nested").unwrap();
    std::fs::write(root.path().join("x\\y"), b"sibling").unwrap();
    let _nested = ExclusiveResourceKey::HostPath(root.path().join("x").join("y"))
        .acquire()
        .unwrap();
    let _sibling = ExclusiveResourceKey::HostPath(root.path().join("x\\y"))
        .acquire()
        .unwrap();
}

#[test]
fn nested_host_paths_overlap_their_parents() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("saves")).unwrap();
    let saves = root.path().join("saves");
    let lease = ExclusiveResourceKey::HostPath(saves.clone())
        .acquire()
        .unwrap();
    assert!(
        ExclusiveResourceKey::HostPath(root.path().to_owned())
            .acquire()
            .is_err()
    );
    assert!(
        ExclusiveResourceKey::HostPath("/".into())
            .acquire()
            .is_err()
    );
    drop(lease);
    assert!(!ExclusiveResourceKey::HostPath(saves).is_held());
}
