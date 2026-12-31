use polymer_vfs::{
    CreateOptions, FilesystemPlan, FinalizationReason, NandVolumeFactory, OpenOptions, Permissions,
    Resource, ResourceOrigin, VfsPathBuf,
};
use std::sync::Arc;

use polymer_consolestorage::DirectoryCodec;
use polymer_consolestorage::savegame::{Package, SaveDepotId};
use polymer_library::keys::KeyStore;
use polymer_library::{ConsoleStorage, StorageKind, StorageManager};

#[tokio::test]
async fn switch_saves_survive_reopen_and_restore_independently_of_other_titles() {
    let dir = tempfile::tempdir().unwrap();
    let manager = StorageManager::new(dir.path());
    let platform = "NINTENDO_NSW";
    let store = KeyStore::open(dir.path().join("keys")).await.unwrap();
    let keys = Arc::new(store.for_platform(platform).unwrap());
    let nand = manager
        .create(StorageKind::Nand, platform, None)
        .await
        .unwrap();
    let volume = manager
        .create(StorageKind::SaveRepo, platform, None)
        .await
        .unwrap();
    let nand_id = nand.metadata().await.unwrap().id;
    let save_id = volume.metadata().await.unwrap().id;
    let title = SaveDepotId(0x0100abcd00002000);
    let account = "user/save/0000000000000001/0/main";
    let device = "user/save/0000000000000003/0/world";
    let unknown = "user/save/invalid/unknown/file";
    let other = "user/save/0000000000000004/0/world";
    let guest = "user/save/0000000000000000/00000000000000010000000000000000/0100ABCD00002000";
    let (checkpoint, account_id) = {
        let saves = volume.save_repo().unwrap();
        let nand = nand.as_nand().unwrap();
        let package = Package::new(None, Some("0100ABCD00002000".into()));
        assert_eq!(saves.infer_save_depot(&package), title);
        let _watch = saves.watch_saves(&[title]).unwrap();
        let view = nand
            .compose(Some(saves.clone()), keys.clone())
            .await
            .unwrap();
        let mut extra = [0; 512];
        extra[..8].copy_from_slice(&title.0.to_le_bytes());
        extra[8] = 1;
        extra[32] = 1;
        view.create("user/save/0000000000000001/ExtraData0")
            .unwrap()
            .write_all_at(0, &extra)
            .unwrap();
        for path in [
            account,
            device,
            other,
            "system/save/8000000000000000/0/index",
            "user/saveMeta/0000000000000001/meta",
            unknown,
            "temp/cache",
        ] {
            view.create(path)
                .unwrap()
                .write_all_at(0, b"first")
                .unwrap();
        }
        assert!(!nand.root().exists(account));
        assert!(!nand.is_dirty().unwrap());
        let account_id = saves
            .enumerate_saves()
            .unwrap()
            .into_iter()
            .find(|s| account.starts_with(&s.root_path))
            .unwrap()
            .id;
        assert_eq!(account_id, title);
        let checkpoint = polymer_consolestorage::Save::new(saves.as_ref(), account_id)
            .checkpoint()
            .await
            .unwrap()
            .unwrap();
        for path in [account, device, other, "user/save/0000000000000002/0/main"] {
            view.create(path)
                .unwrap()
                .write_all_at(0, b"second")
                .unwrap();
        }
        view.create_dir_all("user/save/0000000000000005/0").unwrap();
        let mut plan = FilesystemPlan::default();
        let codec = DirectoryCodec {
            context: [
                ("titleId".into(), "0100ABCD00002000".into()),
                ("userId".into(), "00000000000000010000000000000000".into()),
            ]
            .into(),
            build: Arc::new(move |input| {
                Ok([
                    (guest.to_owned(), input.saves["account"].clone()),
                    (
                        "user/save/guest/device".into(),
                        input.saves["device"].clone(),
                    ),
                ]
                .into())
            }),
        };
        plan.mount_storage(
            VfsPathBuf::new("/nand").unwrap(),
            Arc::new(Resource::new(
                Arc::new(NandVolumeFactory::new(
                    nand,
                    view,
                    Some(saves.clone()),
                    vec![save_id, nand_id],
                )),
                Permissions::ALL,
                ResourceOrigin::Scratch,
            )),
            Permissions::ALL,
            Some(polymer_vfs::StorageCodec::Directories(codec)),
        );
        let fs = plan.seal().unwrap();
        fs.materialize().unwrap();
        assert!(!saves.exists("user/save/0000000000000005/ExtraData0"));
        let mut bytes = [0; 6];
        fs.open(
            &VfsPathBuf::new(format!("/nand/{guest}/main")).unwrap(),
            OpenOptions::read_only(),
        )
        .unwrap()
        .read(0, &mut bytes)
        .unwrap();
        assert_eq!(&bytes, b"second");
        let pending = VfsPathBuf::new(format!("/nand/{guest}/pending")).unwrap();
        let committed = VfsPathBuf::new(format!("/nand/{guest}/slot")).unwrap();
        fs.create_file(&pending, CreateOptions::default()).unwrap();
        let file = fs
            .open(
                &pending,
                OpenOptions {
                    write: true,
                    ..OpenOptions::read_only()
                },
            )
            .unwrap();
        assert_eq!(file.write(0, b"eden").unwrap(), 4);
        file.flush().unwrap();
        drop(file);
        fs.rename(&pending, &committed).unwrap();
        fs.create_file(
            &VfsPathBuf::new("/nand/user/save/guest/device/device-data").unwrap(),
            CreateOptions::default(),
        )
        .unwrap();
        fs.finalize(FinalizationReason::ProcessExited).unwrap();
        saves.checkpoint_saves().await.unwrap();
        (checkpoint, account_id)
    };
    drop((nand, volume));
    let ConsoleStorage::SaveRepo(saves) = manager
        .open(StorageKind::SaveRepo, platform, save_id)
        .await
        .unwrap()
    else {
        panic!()
    };
    let nand = manager
        .open(StorageKind::Nand, platform, nand_id)
        .await
        .unwrap()
        .as_nand()
        .unwrap();
    assert_eq!(
        saves
            .read_bytes("user/save/0000000000000001/0/slot")
            .unwrap(),
        b"eden"
    );
    let native_device = saves
        .enumerate_saves()
        .unwrap()
        .into_iter()
        .find(|s| s.description == "Device")
        .unwrap();
    assert_ne!(native_device.id, account_id);
    assert_eq!(native_device.root_path, "user/save/0000000000000005");
    assert!(saves.exists(&format!("{}/0/device-data", native_device.root_path)));
    polymer_consolestorage::Save::new(saves.as_ref(), account_id)
        .restore(checkpoint.id)
        .await
        .unwrap();
    let view = nand.compose(Some(saves.clone()), keys).await.unwrap();
    assert!(!view.exists("user/save/0000000000000001/0/slot"));
    let index = view
        .read_bytes("system/save/8000000000000000/0/imkvdb.arc")
        .unwrap();
    assert_eq!(u32::from_le_bytes(index[8..12].try_into().unwrap()), 2);
    assert!(view.exists(&format!("{}/0/device-data", native_device.root_path)));
    assert_eq!(view.read_bytes(account).unwrap(), b"first");
    assert_eq!(view.read_bytes(device).unwrap(), b"second");
    assert_eq!(view.read_bytes(other).unwrap(), b"second");
    assert!(!view.exists("temp/cache"));
    assert_eq!(
        view.read_bytes("user/save/0000000000000002/0/main")
            .unwrap(),
        b"second"
    );
    assert_eq!(
        view.read_bytes("system/save/8000000000000000/0/index")
            .unwrap(),
        b"first"
    );
    assert_eq!(
        view.read_bytes("user/saveMeta/0000000000000001/meta")
            .unwrap(),
        b"first"
    );
    assert!(!view.exists(unknown));
    let path = "system/save/8000000000000000/0/imkvdb.arc";
    view.create(path)
        .unwrap()
        .write_all_at(0, &index[..16])
        .unwrap();
    assert!(saves.enumerate_saves().is_err());
    assert!(saves.checkpoint_saves().await.is_err());
    assert!(saves.recently_deleted().unwrap().is_empty());
    view.create(path).unwrap().write_all_at(0, &index).unwrap();
    assert!(
        saves
            .enumerate_saves()
            .unwrap()
            .into_iter()
            .any(|s| s.id == account_id)
    );
}
