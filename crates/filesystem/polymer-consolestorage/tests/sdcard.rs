use polymer_consolestorage::{
    ConsoleStorage, MemoryCardSession, PlatformRepository, StorageKind,
    savegame::sdcard::CardSession,
};
use std::{
    fs,
    io::{Seek, SeekFrom, Write},
};
use uuid::Uuid;

#[tokio::test]
async fn card_recovers_fat_writes_and_keeps_modified_and_deleted_files_across_updates() {
    let dir = tempfile::tempdir().unwrap();
    let repository = PlatformRepository::open(dir.path().join("repo"), "NINTENDO_WII").unwrap();
    let id = Uuid::now_v7();
    let kind = StorageKind::MemoryCard;
    let volume =
        ConsoleStorage::create(kind, "NINTENDO_WII", repository.volume(kind, id), id, None)
            .await
            .unwrap();
    let repo = volume.save_repo().unwrap();
    let state = dir.path().join("session");
    let lease = std::sync::Arc::new(tempfile::tempdir_in(dir.path()).unwrap());
    let pack = lease.path();
    let layers = [polymer_consolestorage::nand::ModLayer {
        lease: lease.clone(),
        mount: polymer_consolestorage::TitleMount {
            host: pack.to_owned(),
            install_path: String::new(),
        },
        hidden: Default::default(),
    }];
    fs::create_dir_all(pack.join("apps/example")).unwrap();
    for file in ["apps/example/boot.dol", "save.bin", "discard.bin"] {
        fs::write(pack.join(file), b"original").unwrap()
    }
    let mut payload: Vec<u8> = (0..100000).map(|i| (i % 251) as u8).collect();
    fs::write(pack.join("large.bin"), &payload).unwrap();
    let session = CardSession::prepare(repo.clone(), state.clone(), &layers).unwrap();
    assert!(CardSession::prepare(repo.clone(), state.clone(), &layers).is_err());
    assert!(repo.enumerate_saves().unwrap().is_empty());
    let mut image = session.mount().unwrap();
    image.rewind().unwrap();
    {
        let fat = fatfs::FileSystem::new(image, fatfs::FsOptions::new()).unwrap();
        let root = fat.root_dir();
        root.open_file("save.bin")
            .unwrap()
            .write_all(b"modified")
            .unwrap();
        {
            let mut file = root.open_file("large.bin").unwrap();
            file.seek(SeekFrom::Start(32766)).unwrap();
            file.write_all(b"overlap").unwrap();
            payload[32766..32773].copy_from_slice(b"overlap");
        }
        root.rename("large.bin", &root, "renamed.bin").unwrap();
        root.remove("discard.bin").unwrap();
        root.create_file("New save.bin")
            .unwrap()
            .write_all(b"progress")
            .unwrap();
    }
    drop(session);
    for file in ["apps/example/boot.dol", "save.bin", "discard.bin"] {
        fs::remove_file(pack.join(file)).unwrap();
        fs::write(pack.join(file), b"updated").unwrap()
    }
    let session = CardSession::prepare(repo.clone(), state.clone(), &layers).unwrap();
    assert_eq!(
        fs::read(session.tree.path().join("apps/example/boot.dol")).unwrap(),
        b"updated"
    );
    assert_eq!(repo.read_bytes("card/files/save.bin").unwrap(), b"modified");
    assert_eq!(
        repo.read_bytes("card/files/New save.bin").unwrap(),
        b"progress"
    );
    assert!(!repo.exists("card/files/apps/example/boot.dol"));
    assert!(!session.tree.path().join("discard.bin").exists());
    assert!(!session.tree.path().join("large.bin").exists());
    assert!(!repo.exists("card/files/discard.bin"));
    assert_eq!(repo.read_bytes("card/files/renamed.bin").unwrap(), payload);
    assert!(!repo.exists("card/files/large.bin"));
    assert!(repo.checkpoint_saves().await.unwrap());
    drop(session);
    let bare = CardSession::prepare(repo.clone(), state.clone(), &[]).unwrap();
    assert!(!bare.tree.path().join("apps/example/boot.dol").exists());
    assert_eq!(
        fs::read(bare.tree.path().join("save.bin")).unwrap(),
        b"modified"
    );
    let view = bare.view(None).unwrap();
    let handle = view.storage().open(view.entry(), true).unwrap();
    bare.finish(Some(&view), true).unwrap();
    assert!(bare.view(None).is_err());
    assert!(handle.write_at(0, &[0]).is_err());
    bare.finish(Some(&view), true).unwrap();
    drop(bare);
    let fresh = CardSession::prepare(repo.clone(), state.clone(), &[]).unwrap();
    let fresh_view = fresh.view(None).unwrap();
    assert!(handle.read_at(0, &mut [0; 1]).is_err());
    fresh.finish(Some(&fresh_view), false).unwrap();
    drop(fresh);
    let opened = ConsoleStorage::open(kind, repository.volume(kind, id))
        .await
        .unwrap();
    assert_eq!(
        opened
            .save_repo()
            .unwrap()
            .read_bytes("card/files/save.bin")
            .unwrap(),
        b"modified"
    );
}
