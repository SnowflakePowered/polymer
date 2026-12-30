use std::sync::Arc;

use polymer_consolestorage::StorageKind;
use polymer_consolestorage::impls::wii::WiiNand;
use polymer_library::StorageManager;
use polymer_vfs::ExclusiveResourceKey;

#[tokio::test]
async fn selecting_a_profile_mounts_it_with_the_nand_and_leaves_the_default_free() {
    let directory = tempfile::tempdir().unwrap();
    let manager = Arc::new(StorageManager::new(directory.path()));
    let console = WiiNand::PLATFORM;
    let nand = manager
        .default_volume(StorageKind::Nand, console)
        .await
        .unwrap();
    let default = manager
        .default_volume(StorageKind::SaveRepo, console)
        .await
        .unwrap();
    let selected = manager
        .create(StorageKind::SaveRepo, console, Some("Second".into()))
        .await
        .unwrap()
        .metadata()
        .await
        .unwrap()
        .id;
    let (notifications, _received) = tokio::sync::mpsc::unbounded_channel();
    let (factories, _) = polymer_runtime::launch_storage(
        Some(manager),
        None,
        &["onLaunch".to_owned()],
        &[serde_json::json!({ "console": console, "storage": { "saveProfile": selected } })],
        notifications,
        &polymer_runtime::CheckpointSession::default(),
    )
    .await
    .unwrap();
    let _mount = factories["nand"].materialize().unwrap();
    assert!(ExclusiveResourceKey::Resource(default).acquire().is_ok());
    for id in [selected, nand] {
        assert!(ExclusiveResourceKey::Resource(id).acquire().is_err());
    }
}
