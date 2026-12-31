use futures::stream;
use polymer_consolestorage::savegame::{SaveDepotId, SaveInstall};
use polymer_consolestorage::{ConsoleStorage, PlatformRepository, StorageKind};
use uuid::Uuid;

#[tokio::test]
async fn switch_import_validates_the_whole_depot_before_replacing_files() {
    let directory = tempfile::tempdir().unwrap();
    let platform = "NINTENDO_NSW";
    let repo = PlatformRepository::open(directory.path().join("platform"), platform).unwrap();
    let mut profiles = Vec::new();
    for _ in 0..2 {
        let id = Uuid::new_v4();
        let volume = repo.volume(StorageKind::SaveRepo, id);
        let ConsoleStorage::SaveRepo(saves) =
            ConsoleStorage::create(StorageKind::SaveRepo, platform, volume, id, None)
                .await
                .unwrap()
        else {
            panic!()
        };
        profiles.push(saves);
    }
    let source = &profiles[0];
    let target = &profiles[1];
    let id = SaveDepotId(0x0100abcd00002000);
    let first = "user/save/0000000000000007/0/main";
    let second = "user/save/0000000000000007/0/world";
    let mut extra = [0; 512];
    extra[..8].copy_from_slice(&id.0.to_le_bytes());
    extra[8] = 1;
    extra[32] = 1;
    source
        .install_bytes(&extra, "user/save/0000000000000007/ExtraData0")
        .unwrap();
    target
        .install_bytes(&extra, "user/save/0000000000000009/ExtraData0")
        .unwrap();
    extra[8] = 2;
    target
        .install_bytes(&extra, "user/save/0000000000000007/ExtraData0")
        .unwrap();
    target.install_bytes(b"other", first).unwrap();
    source.install_bytes(b"new", first).unwrap();
    source.install_bytes(b"shared", second).unwrap();
    let first = "user/save/0000000000000009/0/main";
    let second = "user/save/0000000000000009/0/world";
    target.install_bytes(b"original", first).unwrap();

    for invalid in [
        "user/save/0000000000000008/0/world",
        "user/save/0000000000000007/0/../main",
        "user/save/0000000000000007/0/MAIN",
    ] {
        let mut blobs = source.export_save(&id).unwrap().blobs;
        blobs[1].target_path = invalid.into();
        assert!(
            target
                .install_save(SaveInstall::new(Box::pin(stream::iter(blobs))))
                .await
                .is_err()
        );
        assert_eq!(target.read_bytes(first).unwrap(), b"original");
    }
    let mut blobs = source.export_save(&id).unwrap().blobs;
    blobs[1].bytes.clear();
    assert!(
        target
            .install_save(SaveInstall::new(Box::pin(stream::iter(blobs))))
            .await
            .is_err()
    );
    assert_eq!(target.read_bytes(first).unwrap(), b"original");
    target
        .install_bytes(b"slot", &format!("{second}/slot"))
        .unwrap();
    let blobs = source.export_save(&id).unwrap().blobs;
    let imported = target
        .install_save(SaveInstall::new(Box::pin(stream::iter(blobs))))
        .await
        .unwrap();
    assert_eq!(imported.id, id);
    assert_eq!(
        target
            .read_bytes("user/save/0000000000000007/0/main")
            .unwrap(),
        b"other"
    );
    assert_eq!(target.read_bytes(first).unwrap(), b"new");
    assert_eq!(target.read_bytes(second).unwrap(), b"shared");
    source
        .install_bytes(b"later", "user/save/0000000000000007/0/main")
        .unwrap();
    let save = polymer_consolestorage::Save::new(source.as_ref(), id);
    save.copy_to(target.as_ref()).await.unwrap();
    let copied = target
        .enumerate_saves()
        .unwrap()
        .into_iter()
        .find(|s| s.id == id)
        .unwrap();
    let copied_path = format!("{}/0/main", copied.root_path);
    assert_eq!(target.read_bytes(&copied_path).unwrap(), b"later");
    assert_eq!(
        target
            .read_bytes("user/save/0000000000000007/0/main")
            .unwrap(),
        b"other"
    );
    let target_save = polymer_consolestorage::Save::new(target.as_ref(), id);
    let before = target.recently_deleted().unwrap();
    target_save.delete().await.unwrap();
    assert!(!target.exists(&copied_path));
    let deleted = target.recently_deleted().unwrap();
    let deletion = deleted
        .iter()
        .find(|d| !before.iter().any(|old| old.deletion_id == d.deletion_id))
        .unwrap();
    target.restore_deleted(deletion.deletion_id).await.unwrap();
    let restored = target
        .enumerate_saves()
        .unwrap()
        .into_iter()
        .find(|s| s.id == id)
        .unwrap();
    assert_eq!(
        target
            .read_bytes(&format!("{}/0/main", restored.root_path))
            .unwrap(),
        b"later"
    );
    assert_eq!(
        target
            .read_bytes("user/save/0000000000000007/0/main")
            .unwrap(),
        b"other"
    );
}
