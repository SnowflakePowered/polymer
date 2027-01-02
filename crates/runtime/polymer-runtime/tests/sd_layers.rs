use polymer_library::{
    Directories, GameCatalog, IdentifiedLaunchable, ImportOrigin, LaunchableUri, StorageKind,
    StorageManager, games::VariantDisc,
};
use polymer_vfs::{
    FilesystemPlan, FinalizationReason, OpenOptions, Permissions, Resource, ResourceOrigin,
    VfsPathBuf,
};
use serde_json::json;
use std::sync::Arc;

#[tokio::test]
async fn sd_launcher_and_fat_image_share_the_selected_variant_card() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = Directories::rooted(tmp.path(), tmp.path());
    let catalog = Arc::new(GameCatalog::open_local(&dirs).await.unwrap());
    let manager = Arc::new(StorageManager::new(dirs.consolestorage()));
    let platform = "NINTENDO_WII";
    let root = tmp.path().join("pack");
    std::fs::create_dir_all(root.join("apps/mod")).unwrap();
    std::fs::write(root.join("apps/mod/boot.elf"), b"launcher").unwrap();
    let (base, _) = catalog
        .import_package(
            IdentifiedLaunchable {
                manifest: None,
                path: LaunchableUri::file(tmp.path().join("base.wbfs")).unwrap(),
                entrypoint: None,
                package: None,
                binary_blake3: [9; 32],
                serial: Some("RSBE01".into()),
                title_id: None,
                disc_number: None,
                requires_license: false,
                parent_binary_id: None,
                platform: platform.into(),
            },
            vec![],
            ImportOrigin::Manual,
        )
        .await
        .unwrap();
    let pack = catalog.import_pack(&root, None).await.unwrap().unwrap();
    let step = serde_json::from_value(pack["mods"][0]["id"].clone()).unwrap();
    let game = catalog
        .create_variant(
            "SD",
            &[VariantDisc {
                base: base.id,
                steps: vec![step],
                options: Default::default(),
            }],
        )
        .await
        .unwrap();
    let variant = catalog.variant(game).await.unwrap().unwrap();
    let profile = manager
        .create(StorageKind::MemoryCard, platform, Some("Second".into()))
        .await
        .unwrap();
    let selected = profile.metadata().await.unwrap().id;
    let id = manager
        .open_keyed(
            StorageKind::MemoryCard,
            platform,
            &variant.save_key,
            "sd",
            Some(&selected.to_string()),
        )
        .await
        .unwrap();
    let keyed = manager
        .open(StorageKind::MemoryCard, platform, id)
        .await
        .unwrap();
    keyed
        .save_repo()
        .unwrap()
        .install_bytes(b"updated!", "card/files/apps/mod/boot.elf")
        .unwrap();
    let mut args = json!({"console":platform,"__game":game,"__variant":variant.save_key,"storage":{"sd":selected}});
    let (notifications, _received) = tokio::sync::mpsc::unbounded_channel();
    let (factories, content) = polymer_runtime::launch_storage(
        Some(manager.clone()),
        Some(catalog),
        &["onLaunch".into()],
        &[args.clone()],
        notifications,
        &polymer_runtime::CheckpointSession::default(),
    )
    .await
    .unwrap();
    content.bind(&mut args);
    let launcher = args["mods"][0]["entrypoint"].as_str().unwrap();
    assert_eq!(launcher, "apps/mod/boot.elf");
    let mut plan = FilesystemPlan::default();
    let raw = VfsPathBuf::new("/sd.raw").unwrap();
    plan.mount_storage(
        raw.clone(),
        Arc::new(Resource::new(
            factories.devices["sd"].clone(),
            Permissions::ALL,
            ResourceOrigin::Scratch,
        )),
        Permissions::ALL,
        None,
    );
    plan.mount_tree(
        VfsPathBuf::new("/Card").unwrap(),
        Arc::new(Resource::new(
            factories.directories["content:0"].clone(),
            Permissions::ALL,
            ResourceOrigin::Scratch,
        )),
        Permissions::ALL,
    );
    let fs = plan.seal().unwrap();
    fs.materialize().unwrap();
    let mut bytes = [0; 512];
    let card = fs
        .open(
            &raw,
            OpenOptions {
                read: true,
                write: true,
                truncate: false,
            },
        )
        .unwrap();
    card.read(0, &mut bytes).unwrap();
    assert_eq!(&bytes[510..], &[0x55, 0xaa]);
    let boot = fs
        .open(
            &VfsPathBuf::new(format!("/Card/{launcher}")).unwrap(),
            OpenOptions::default(),
        )
        .unwrap();
    boot.read(0, &mut bytes).unwrap();
    assert_eq!(&bytes[..8], b"updated!");
    let mut sectors = vec![0; 64 * 1024];
    let mut offset = 0;
    loop {
        let count = card.read(offset, &mut sectors).unwrap();
        assert_ne!(count, 0, "launcher missing from FAT image");
        if let Some(index) = sectors[..count]
            .chunks(512)
            .position(|sector| sector.starts_with(b"updated!"))
        {
            offset += (index * 512) as u64;
            break;
        }
        offset += count as u64;
    }
    assert_eq!(card.write(offset, b"changed!").unwrap(), 8);
    fs.finalize(FinalizationReason::LaunchFailed).unwrap();
    assert!(card.read(offset, &mut bytes).is_err());
    assert_eq!(
        keyed
            .save_repo()
            .unwrap()
            .read_bytes("card/files/apps/mod/boot.elf")
            .unwrap(),
        b"changed!"
    );
    assert!(
        profile
            .save_repo()
            .unwrap()
            .enumerate_saves()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn wii_can_mount_a_normal_card_without_a_variant_or_launcher() {
    let tmp = tempfile::tempdir().unwrap();
    let manager = Arc::new(StorageManager::new(tmp.path()));
    let platform = "NINTENDO_WII";
    let id = manager
        .default_volume(StorageKind::MemoryCard, platform)
        .await
        .unwrap();
    let (notifications, _received) = tokio::sync::mpsc::unbounded_channel();
    let args = json!({"console":platform,"storage":{"sd":id}});
    let (factories, _) = polymer_runtime::launch_storage(
        Some(manager),
        None,
        &["onLaunch".into()],
        &[args],
        notifications,
        &polymer_runtime::CheckpointSession::default(),
    )
    .await
    .unwrap();
    let path = VfsPathBuf::new("/sd.raw").unwrap();
    let mut plan = FilesystemPlan::default();
    plan.mount_storage(
        path.clone(),
        Arc::new(Resource::new(
            factories.devices["sd"].clone(),
            Permissions::ALL,
            ResourceOrigin::Scratch,
        )),
        Permissions::ALL,
        None,
    );
    let fs = plan.seal().unwrap();
    fs.materialize().unwrap();
    let mut sector = [0; 512];
    let card = fs.open(&path, OpenOptions::default()).unwrap();
    card.read(0, &mut sector).unwrap();
    assert_eq!(&sector[510..], &[0x55, 0xaa]);
    fs.finalize(FinalizationReason::ProcessExited).unwrap();
}
